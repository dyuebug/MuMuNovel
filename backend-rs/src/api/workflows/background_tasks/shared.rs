use super::*;
use crate::tasks::shared::{Claim, LiveSnapshot, SharedTasks};
use axum::response::{
    sse::{Event, KeepAlive, Sse},
    Response,
};
use std::time::Duration;

pub(super) fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"success":false,"code":"task_store_unavailable"})),
    )
        .into_response()
}

pub(super) async fn admit(
    store: &SharedTasks,
    record: &TaskRecord,
    payload: &Value,
) -> Result<Option<TaskRecord>, AuthenticatedTaskCreateError> {
    let unavailable = |_| AuthenticatedTaskCreateError::StorageUnavailable;
    let tx = store.begin().await.map_err(unavailable)?;
    SharedTasks::lock_admission(&tx)
        .await
        .map_err(unavailable)?;
    let existing = store
        .admit(&tx, record, payload)
        .await
        .map_err(unavailable)?;
    if existing.is_none() {
        let usage = SharedTasks::other_active(&tx, record)
            .await
            .map_err(unavailable)?;
        if let Some(scope) = usage.exceeded(crate::tasks::capacity::limits(), &record.project_id) {
            return Err(AuthenticatedTaskCreateError::Capacity(scope));
        }
        audit_before_admission(&tx, record, payload).await?;
    }
    tx.commit().await.map_err(unavailable)?;
    Ok(existing)
}

pub(super) async fn watch_lease(registry: &TaskRegistry, id: &str) {
    let Some(store) = &registry.shared else {
        return std::future::pending().await;
    };
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        if !matches!(
            tokio::time::timeout(Duration::from_secs(8), store.renew(id)).await,
            Ok(Ok(true))
        ) {
            tracing::warn!(task_id = id, "background task lease ended");
            return;
        }
    }
}

pub(crate) fn start_worker(
    db: DatabaseConnection,
    store: SharedTasks,
    imports: Arc<BookImportService>,
    runtime: crate::api::autopilot::runs::NovelAutopilotDispatchRuntime,
) {
    tokio::spawn(async move {
        let mut cleanup = tokio::time::interval(Duration::from_secs(30));
        loop {
            tokio::select! {
                _=cleanup.tick()=>{
                    if store.prune().await.is_err(){tracing::warn!("shared task cleanup failed");}
                }
                _=tokio::time::sleep(Duration::from_secs(2))=>{}
            }
            let mut interrupted = false;
            for _ in 0..16 {
                match store.claim().await {
                    Ok(Some(Claim::Execute(next, record, payload))) => {
                        let payload = prepare_task_execution_payload(&record, payload);
                        let registry = TaskRegistry::from_shared(next.clone());
                        let mut hub = TaskStreamHub::new();
                        hub.shared = Some(next);
                        spawn_task_execution(
                            db.clone(),
                            registry,
                            hub,
                            imports.clone(),
                            None,
                            *record,
                            payload,
                        );
                    }
                    Ok(Some(Claim::Interrupted)) => interrupted = true,
                    Ok(None) => break,
                    Err(_) => {
                        tracing::warn!("shared task claim failed");
                        break;
                    }
                }
            }
            if interrupted {
                crate::api::autopilot::runs::spawn_startup_reconciliation(
                    db.clone(),
                    runtime.clone(),
                );
            }
        }
    });
}

struct Subscription {
    _active: crate::api::system::runtime_metrics::Subscription,
    store: SharedTasks,
    id: String,
    user: String,
    position: (i64, i64),
    pending: std::collections::VecDeque<String>,
    finished: bool,
}

impl Subscription {
    fn receive(&mut self, snapshot: LiveSnapshot) {
        let task = snapshot.task;
        if snapshot.cursor - self.position.1 > snapshot.events.len() as i64 {
            self.pending
                .push_back(json!(build_connected_task_event(&self.id, &task)).to_string());
        }
        self.pending
            .extend(snapshot.events.into_iter().map(|event| event.to_string()));
        let changed = self.position.0 != snapshot.version;
        self.position = (snapshot.version, snapshot.cursor);
        if !changed {
            return;
        }
        let mut event = TaskEvent {
            event_type: "progress".into(),
            task_id: Some(self.id.clone()),
            message: Some(task.message),
            progress: Some(task.progress),
            status: Some(task.status.to_string()),
            content: None,
            data: task.result,
            error: task.error,
        };
        self.finished = task.status.is_terminal();
        event.event_type = match task.status {
            TaskStatus::Completed => {
                event.event_type = "result".into();
                self.pending.push_back(json!(event).to_string());
                "done"
            }
            TaskStatus::Cancelled => "cancelled",
            TaskStatus::Failed => "error",
            _ => "progress",
        }
        .into();
        self.pending.push_back(json!(event).to_string());
    }

    async fn next(mut self) -> Option<(Result<Event, std::convert::Infallible>, Self)> {
        loop {
            if let Some(data) = self.pending.pop_front() {
                return Some((Ok(Event::default().data(data)), self));
            }
            if self.finished {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(350)).await;
            match self
                .store
                .snapshot(&self.id, &self.user, Some(self.position))
                .await
            {
                Ok(Some(snapshot)) => self.receive(snapshot),
                Ok(None) => continue,
                Err(_) => return None,
            }
        }
    }
}

pub(super) async fn stream(store: SharedTasks, id: String, user: String) -> Response {
    let snapshot = match store.snapshot(&id, &user, None).await {
        Ok(Some(snapshot)) => snapshot,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(_) => return unavailable(),
    };
    let initial = json!(build_connected_task_event(&id, &snapshot.task)).to_string();
    let state = Subscription {
        _active: crate::api::system::runtime_metrics::Subscription::open(),
        store,
        id,
        user,
        position: (snapshot.version, snapshot.cursor),
        pending: [initial].into(),
        finished: snapshot.task.status.is_terminal(),
    };
    Sse::new(futures::stream::unfold(state, Subscription::next))
        .keep_alive(KeepAlive::default())
        .into_response()
}
