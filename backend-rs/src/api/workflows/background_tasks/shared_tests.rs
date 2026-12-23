use super::*;
use crate::tasks::shared::{Claim, SharedTasks};
use sea_orm::{ConnectionTrait, Database};
use std::time::Duration;

async fn put(
    store: &SharedTasks,
    id: &str,
    user: &str,
    kind: &str,
) -> Result<Option<TaskRecord>, AuthenticatedTaskCreateError> {
    let mut task = TaskRecord::new(
        id.into(),
        kind.into(),
        user.into(),
        "project".into(),
        "interactive".into(),
    );
    task.payload_fingerprint = Some("request".into());
    shared::admit(store, &task, &json!({"text":"test"})).await
}

#[tokio::test]
async fn late_workflow_update_returns_terminal_record_without_changing_it() {
    let registry = TaskRegistry::new();
    let mut record = TaskRecord::new(
        "late".into(),
        "polish_text".into(),
        "owner".into(),
        "p".into(),
        "interactive".into(),
    );
    record.status = TaskStatus::Cancelled;
    record.progress = 40;
    registry.insert(record).await;
    let revision = registry.revision();
    for (user, expected) in [("other", StatusCode::FORBIDDEN), ("owner", StatusCode::OK)] {
        let response = update_workflow_state(
            Extension(Claims {
                sub: user.into(),
                username: user.into(),
                is_admin: false,
                exp: 0,
                iat: 0,
            }),
            Extension(registry.clone()),
            Extension(TaskStreamHub::new()),
            Path("late".into()),
            Json(serde_json::from_value(json!({"progress":99})).unwrap()),
        )
        .await
        .into_response();
        assert_eq!(response.status(), expected);
    }
    assert_eq!(registry.revision(), revision);
    assert_eq!(registry.get("late").await.unwrap().progress, 40);
}

async fn check_expired_invalid_and_sensitive_tasks(db: &DatabaseConnection, store: &SharedTasks) {
    put(store, "broken", "first", "polish_text").await.unwrap();
    let task = TaskRecord::new(
        "sensitive".into(),
        "polish_text".into(),
        "second".into(),
        "project".into(),
        "interactive".into(),
    );
    shared::admit(store, &task, &json!({"options":[{"api-Key":"synthetic"}]}))
        .await
        .unwrap();
    db.execute_unprepared(
        "UPDATE background_tasks SET record=record-'progress',lease_until=now()-interval '2 minutes'
         WHERE task_id='broken'",
    ).await.unwrap();
    let changed = db
        .execute_unprepared(
            "UPDATE background_tasks SET lease_until=now()-interval '1 minute'
         WHERE task_id='sensitive' AND replay_payload IS NULL",
        )
        .await
        .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    for id in ["broken", "sensitive"] {
        assert!(matches!(
            store.claim().await.unwrap(),
            Some(Claim::Interrupted)
        ));
        let record = store.get(id).await.unwrap().unwrap();
        assert_eq!(record.status, TaskStatus::Failed);
        if id == "broken" {
            assert_eq!(
                record.terminal_reason.as_deref(),
                Some("invalid_task_record")
            );
            assert_eq!(record.review_required, Some(true));
        }
    }
    assert!(store.claim().await.unwrap().is_none());
}

async fn check_admission_snapshot(store: &SharedTasks, existing_id: &str) {
    use crate::tasks::{capacity::Limits, shared::AdmissionResult};
    let mut task = TaskRecord::new(
        "probe".into(),
        "polish_text".into(),
        "user".into(),
        "project".into(),
        "interactive".into(),
    );
    task.payload_fingerprint = Some("another".into());
    let tx = store.begin().await.unwrap();
    let AdmissionResult::Inserted(usage) = store.admit(&tx, &task, &json!({})).await.unwrap()
    else {
        panic!("new fingerprint should insert");
    };
    assert_eq!((usage.global, usage.user, usage.project), (1, 1, 1));
    assert_eq!(
        usage.exceeded(
            &Limits {
                global: 1,
                ..Limits::default()
            },
            "project"
        ),
        Some("global")
    );
    tx.rollback().await.unwrap();
    assert!(store.get("probe").await.unwrap().is_none());

    task.payload_fingerprint = Some("request".into());
    let tx = store.begin().await.unwrap();
    let AdmissionResult::Existing(existing) = store.admit(&tx, &task, &json!({})).await.unwrap()
    else {
        panic!("duplicate should skip capacity check");
    };
    assert_eq!(existing.task_id, existing_id);
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires an empty disposable PostgreSQL database"]
async fn postgres_shared_background_task_lifecycle() {
    let url = std::env::var("MUMU_SHARED_TASK_TEST_DATABASE_URL").expect("disposable database URL");
    let db = Database::connect(&url).await.unwrap();
    assert!(SharedTasks::connect(db.clone()).await.is_err());
    for statement in include_str!("../../../services/system/schema_migration_shared_tasks.sql")
        .split(';')
        .filter(|s| !s.trim().is_empty())
    {
        db.execute_unprepared(statement).await.unwrap();
    }
    let a = SharedTasks::connect(db.clone()).await.unwrap();
    let b = SharedTasks::connect(Database::connect(&url).await.unwrap())
        .await
        .unwrap();
    let (left, right) = tokio::join!(
        put(&a, "one", "user", "polish_text"),
        put(&b, "two", "user", "polish_text")
    );
    let (owner, peer, id) = match (left.unwrap(), right.unwrap()) {
        (None, Some(existing)) => {
            assert_eq!(existing.task_id, "one");
            (&a, &b, "one")
        }
        (Some(existing), None) => {
            assert_eq!(existing.task_id, "two");
            (&b, &a, "two")
        }
        _ => panic!("expected a single winner"),
    };
    check_admission_snapshot(peer, id).await;
    assert!(put(peer, "other", "other", "polish_text")
        .await
        .unwrap()
        .is_none());
    assert!(put(peer, "audit", "user", "novel_autopilot").await.is_err());
    assert!(owner.get("audit").await.unwrap().is_none());
    assert!(peer.snapshot(id, "other", None).await.unwrap().is_none());
    assert_eq!(
        peer.list(
            "user",
            Some("project"),
            Some(&[TaskStatus::Pending]),
            true,
            10
        )
        .await
        .unwrap()
        .len(),
        1
    );
    assert!(!peer.renew(id).await.unwrap());
    assert!(owner.renew(id).await.unwrap());
    let initial = peer.snapshot(id, "user", None).await.unwrap().unwrap();
    let registry = TaskRegistry::from_shared(owner.clone());
    let mut hub = TaskStreamHub::new();
    hub.shared = Some(owner.clone());
    assert!(apply_worker_change(&registry, &hub, id, WorkerChange::Start("start")).await);
    let event = TaskEvent {
        event_type: "chunk".into(),
        task_id: Some(id.into()),
        content: Some("sample".into()),
        message: None,
        progress: None,
        status: None,
        data: None,
        error: None,
    };
    hub.fanout(id, &event).await;
    let live = peer
        .snapshot(id, "user", Some((initial.version, initial.cursor)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(live.task.status, TaskStatus::Running);
    assert_eq!(live.events[0]["content"], "sample");
    let reconnect = peer.snapshot(id, "user", None).await.unwrap().unwrap();
    assert!(reconnect.events.is_empty());
    assert_eq!(reconnect.cursor, live.cursor);
    assert!(peer
        .snapshot(id, "user", Some((live.version, live.cursor)))
        .await
        .unwrap()
        .is_none());
    for _ in 0..201 {
        owner.publish(id, &event).await.unwrap();
    }
    let bounded = peer
        .snapshot(id, "user", Some((0, 0)))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(bounded.events.len(), 200);
    db.execute_unprepared(
        "UPDATE background_tasks SET lease_until=now()-interval '1 minute' WHERE user_id='user'",
    )
    .await
    .unwrap();
    assert!(!owner.renew(id).await.unwrap());
    let (first, second) = tokio::join!(owner.claim(), peer.claim());
    let mut claims = vec![first.unwrap(), second.unwrap()].into_iter().flatten();
    let Claim::Execute(next, record, payload) = claims.next().unwrap() else {
        panic!("should restart")
    };
    assert_eq!(record.task_id, id);
    assert_eq!(payload["text"], "test");
    assert!(claims.next().is_none());
    assert!(!registry.is_active(id).await);
    assert!(registry
        .update(id, |task| task.status = TaskStatus::Completed)
        .await
        .is_none());
    owner.publish(id, &event).await.unwrap();
    assert_eq!(
        peer.snapshot(id, "user", None)
            .await
            .unwrap()
            .unwrap()
            .cursor,
        bounded.cursor
    );
    assert!(peer
        .snapshot(id, "user", Some((live.version, live.cursor)))
        .await
        .unwrap()
        .unwrap()
        .events
        .is_empty());
    let registry = TaskRegistry::from_shared(next.clone());
    let remote = TaskRegistry::from_shared(peer.clone());
    assert!(apply_worker_change(&registry, &hub, id, WorkerChange::Start("running")).await);
    assert!(try_cancel_active_task(&remote, id, "other")
        .await
        .unwrap()
        .is_none());
    assert!(try_cancel_active_task(&remote, id, "user")
        .await
        .unwrap()
        .is_some());
    assert!(!next.renew(id).await.unwrap());
    assert!(registry
        .update(id, |task| task.status = TaskStatus::Completed)
        .await
        .is_none());
    assert_eq!(
        owner.get(id).await.unwrap().unwrap().status,
        TaskStatus::Cancelled
    );
    assert!(put(peer, "manual", "user", "book_import")
        .await
        .unwrap()
        .is_none());
    db.execute_unprepared(
        "UPDATE background_tasks SET lease_until=now()-interval '1 minute' WHERE task_id='manual'",
    )
    .await
    .unwrap();
    assert!(matches!(
        owner.claim().await.unwrap(),
        Some(Claim::Interrupted)
    ));
    assert_eq!(
        peer.get("manual").await.unwrap().unwrap().status,
        TaskStatus::Failed
    );
    check_expired_invalid_and_sensitive_tasks(&db, peer).await;
    db.execute_unprepared("UPDATE background_tasks SET updated_at=now()-interval '3 hours'")
        .await
        .unwrap();
    peer.prune().await.unwrap();
    assert!(peer.get(id).await.unwrap().is_none());
    assert!(peer
        .snapshot(id, "user", Some((live.version, live.cursor)))
        .await
        .is_err());
    assert!(peer.get("other").await.unwrap().is_some());
    tokio::time::timeout(Duration::from_secs(4), shared::watch_lease(&registry, id))
        .await
        .unwrap();
}
