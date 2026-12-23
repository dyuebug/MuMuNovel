use chrono::Utc;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use tokio::sync::{Mutex, RwLock};
use tracing::info;

use crate::tasks::types::{TaskRecord, TaskStatus, UserChange, WorkerChange};

const MAX_TASKS: usize = 2000;
const TERMINAL_TTL_SECS: i64 = 7200;

#[derive(Clone, Hash, PartialEq, Eq)]
struct AdmissionKey {
    user_id: String,
    project_id: String,
    task_type: String,
    fingerprint: String,
}

impl AdmissionKey {
    fn from_record(record: &TaskRecord) -> Option<Self> {
        let fingerprint = record.payload_fingerprint.clone()?;
        Some(Self {
            user_id: record.user_id.clone(),
            project_id: record.project_id.clone(),
            task_type: record.task_type.clone(),
            fingerprint,
        })
    }

    fn matches(&self, task: &TaskRecord) -> bool {
        task.user_id == self.user_id
            && task.project_id == self.project_id
            && task.task_type == self.task_type
            && task.payload_fingerprint.as_ref() == Some(&self.fingerprint)
    }
}

#[derive(Clone)]
pub struct TaskRegistry {
    pub(crate) shared: Option<super::shared::SharedTasks>,
    tasks: Arc<RwLock<HashMap<String, TaskRecord>>>,
    revision: Arc<AtomicU64>,
    admissions: Arc<Mutex<()>>,
}

impl TaskRegistry {
    pub fn new() -> Self {
        Self {
            shared: None,
            tasks: Arc::new(RwLock::new(HashMap::new())),
            revision: Arc::new(AtomicU64::new(0)),
            admissions: Arc::default(),
        }
    }

    pub fn from_shared(shared: super::shared::SharedTasks) -> Self {
        Self {
            shared: Some(shared),
            ..Self::new()
        }
    }

    pub async fn try_get(&self, id: &str) -> Result<Option<TaskRecord>, sea_orm::DbErr> {
        if let Some(store) = &self.shared {
            return store.get(id).await;
        }
        Ok(self.tasks.read().await.get(id).cloned())
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub async fn insert(&self, record: TaskRecord) {
        let mut tasks = self.tasks.write().await;
        tasks.insert(record.task_id.clone(), record);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub async fn get(&self, task_id: &str) -> Option<TaskRecord> {
        self.try_get(task_id).await.unwrap_or_else(|_| {
            tracing::error!("task read failed");
            None
        })
    }

    pub async fn is_active(&self, task_id: &str) -> bool {
        if let Some(store) = &self.shared {
            return store.owns(task_id).await.unwrap_or(false);
        }
        self.tasks
            .read()
            .await
            .get(task_id)
            .is_some_and(|task| task.status.is_active())
    }

    #[cfg(test)]
    pub async fn update<F>(&self, task_id: &str, updater: F) -> Option<TaskRecord>
    where
        F: FnOnce(&mut TaskRecord),
    {
        self.update_if(task_id, |_| true, updater).await
    }

    pub async fn update_if<P, F>(
        &self,
        task_id: &str,
        predicate: P,
        updater: F,
    ) -> Option<TaskRecord>
    where
        P: FnOnce(&TaskRecord) -> bool,
        F: FnOnce(&mut TaskRecord),
    {
        if let Some(store) = &self.shared {
            return store
                .update(task_id, true, predicate, updater)
                .await
                .unwrap_or_else(|_| {
                    tracing::error!("task update failed");
                    None
                });
        }
        // 检查和更新共用一次写锁，避免检查通过后任务被其他协程改为终态。
        let mut tasks = self.tasks.write().await;
        let record = tasks.get_mut(task_id)?;
        if !predicate(record) {
            return None;
        }

        updater(record);
        self.revision.fetch_add(1, Ordering::Relaxed);
        Some(record.clone())
    }

    pub(crate) async fn worker_update(
        &self,
        id: &str,
        change: WorkerChange<'_>,
    ) -> Option<TaskRecord> {
        let start = matches!(change, WorkerChange::Start(_));
        self.update_if(
            id,
            |task| {
                if start {
                    task.status == TaskStatus::Pending
                } else {
                    task.status.is_active()
                }
            },
            |task| change.apply(task),
        )
        .await
    }

    pub(crate) async fn control_update(
        &self,
        id: &str,
        user: &str,
        change: UserChange,
    ) -> Result<Option<TaskRecord>, sea_orm::DbErr> {
        let predicate = |task: &TaskRecord| task.user_id == user && task.status.is_active();
        let apply = |task: &mut TaskRecord| change.apply(task);
        if let Some(store) = &self.shared {
            return store.update(id, false, predicate, apply).await;
        }
        Ok(self.update_if(id, predicate, apply).await)
    }

    pub async fn list_for_user(
        &self,
        user_id: &str,
        project_id: Option<&str>,
        statuses: Option<&[TaskStatus]>,
        active_only: bool,
        limit: Option<usize>,
    ) -> Vec<TaskRecord> {
        if limit == Some(0) {
            return Vec::new();
        }

        let tasks = self.tasks.read().await;
        let mut matches: Vec<_> = tasks
            .values()
            .filter(|task| task.user_id == user_id)
            .filter(|task| project_id.is_none_or(|id| task.project_id == id))
            .filter(|task| !active_only || task.status.is_active())
            .filter(|task| statuses.is_none_or(|allowed| allowed.contains(&task.status)))
            .collect();

        let newest_first = |a: &&TaskRecord, b: &&TaskRecord| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.task_id.cmp(&b.task_id))
        };
        // 先选出需要返回的引用，避免复制其余任务的大型结果和检查点。
        if let Some(n) = limit.filter(|&n| n < matches.len()) {
            matches.select_nth_unstable_by(n, newest_first);
            matches.truncate(n);
        }
        matches.sort_unstable_by(newest_first);
        matches.into_iter().cloned().collect()
    }

    /// 返回已有任务时调用方不得再次调度。无指纹的请求保持独立执行。
    #[cfg(test)]
    async fn admit<E>(
        &self,
        record: &TaskRecord,
        before_insert: impl Future<Output = Result<(), E>>,
    ) -> Result<Option<TaskRecord>, E> {
        self.admit_bounded(record, before_insert, |_| panic!("test capacity exceeded"))
            .await
    }

    pub async fn admit_bounded<E>(
        &self,
        record: &TaskRecord,
        before_insert: impl Future<Output = Result<(), E>>,
        reject: impl FnOnce(&'static str) -> E,
    ) -> Result<Option<TaskRecord>, E> {
        // 只保护准入，审计期间不持有任务读写锁，取消和终态写入仍可进行。
        let _guard = self.admissions.lock().await;
        let tasks = self.tasks.read().await;
        if let Some(key) = AdmissionKey::from_record(record) {
            let existing = tasks
                .values()
                .filter(|task| task.status.is_active() && key.matches(task))
                .max_by_key(|task| task.created_at);
            if let Some(existing) = existing {
                return Ok(Some(existing.clone()));
            }
        }
        let used = super::capacity::Usage::local(tasks.values(), record);
        drop(tasks);
        if let Some(scope) = used.exceeded(super::capacity::limits(), &record.project_id) {
            return Err(reject(scope));
        }
        before_insert.await?;
        self.insert(record.clone()).await;
        Ok(None)
    }

    pub async fn active_task_ids(&self) -> Vec<String> {
        let tasks = self.tasks.read().await;
        tasks
            .iter()
            .filter(|(_, task)| task.status.is_active())
            .map(|(id, _)| id.clone())
            .collect()
    }

    pub async fn snapshot(&self) -> (u64, Vec<TaskRecord>) {
        // 在同一把读锁下取得版本和数据，写盘期间的新修改留给下一轮。
        let tasks = self.tasks.read().await;
        (self.revision(), tasks.values().cloned().collect())
    }

    #[cfg(test)]
    pub async fn all_records(&self) -> Vec<TaskRecord> {
        self.snapshot().await.1
    }

    pub async fn load_records(&self, records: Vec<TaskRecord>) {
        if records.is_empty() {
            return;
        }
        let mut tasks = self.tasks.write().await;
        for record in records {
            tasks.insert(record.task_id.clone(), record);
        }
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    /// 活跃任务不参与淘汰，其数量超过上限时允许暂时超限。
    pub async fn prune_old_tasks(&self) {
        let mut tasks = self.tasks.write().await;
        let before = tasks.len();
        let cutoff = Utc::now() - chrono::Duration::seconds(TERMINAL_TTL_SECS);
        tasks.retain(|_, task| {
            !task.status.is_terminal() || task.completed_at.is_none_or(|time| time > cutoff)
        });
        let removed_expired = before - tasks.len();

        let overflow = tasks.len().saturating_sub(MAX_TASKS);
        if overflow > 0 {
            let mut terminal: Vec<_> = tasks
                .iter()
                .filter(|(_, task)| task.status.is_terminal())
                .map(|(id, task)| (task.completed_at.unwrap_or(task.updated_at), id))
                .collect();
            if overflow < terminal.len() {
                terminal.select_nth_unstable(overflow);
                terminal.truncate(overflow);
            }
            let ids: Vec<_> = terminal.into_iter().map(|(_, id)| id.clone()).collect();
            for id in ids {
                tasks.remove(&id);
            }
        }

        let total_removed = before - tasks.len();
        if total_removed > 0 {
            self.revision.fetch_add(1, Ordering::Relaxed);
            info!(
                "Pruned {} tasks ({} expired, {} overflow), {} remaining",
                total_removed,
                removed_expired,
                total_removed - removed_expired,
                tasks.len()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::Barrier;

    fn record(task_id: &str) -> TaskRecord {
        TaskRecord::new(
            task_id.to_string(),
            "polish_text".to_string(),
            "user-1".to_string(),
            "project-1".to_string(),
            "interactive".to_string(),
        )
    }

    #[tokio::test]
    async fn concurrent_admission_bounds_active_work_and_precedes_audit() {
        let registry = TaskRegistry::new();
        let mut jobs = Vec::new();
        for id in 0..18 {
            let registry = registry.clone();
            jobs.push(tokio::spawn(async move {
                let mut req = record(&id.to_string());
                req.payload_fingerprint = Some(id.to_string());
                registry.admit_bounded(&req, async { Ok(()) }, |s| s).await
            }));
        }
        let mut accepted = 0;
        for job in jobs {
            match job.await.unwrap() {
                Ok(None) => accepted += 1,
                Err("project") => {}
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(accepted, crate::tasks::capacity::limits().project);
        let id = registry.active_task_ids().await.pop().unwrap();
        let duplicate = registry.get(&id).await.unwrap();
        let outcome = registry
            .admit_bounded(&duplicate, async { Err("audit ran") }, |s| s)
            .await;
        assert_eq!(outcome.unwrap().unwrap().task_id, id);
        registry
            .update(&id, |t| t.status = TaskStatus::Cancelled)
            .await;
        assert!(registry
            .admit_bounded(&record("next"), async { Ok(()) }, |s| s)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn failed_admission_can_retry_and_terminal_tasks_do_not_block_reuse() {
        let registry = TaskRegistry::new();
        let mut request = record("first");
        request.payload_fingerprint = Some("same".into());
        let failed = registry
            .admit(&request, async { Err("audit failed") })
            .await;
        assert_eq!(failed.unwrap_err(), "audit failed");
        assert_eq!(registry.revision(), 0);
        assert!(registry.get("first").await.is_none());

        let accept = || async { Ok::<_, ()>(()) };
        assert!(registry.admit(&request, accept()).await.unwrap().is_none());
        registry
            .update("first", |task| task.status = TaskStatus::Completed)
            .await;
        request.task_id = "second".into();
        assert!(registry.admit(&request, accept()).await.unwrap().is_none());
        assert_eq!(registry.active_task_ids().await, ["second"]);
    }

    #[tokio::test]
    async fn admission_is_scoped_and_unfingerprinted_requests_remain_independent() {
        let registry = TaskRegistry::new();
        let mut original = record("original");
        original.payload_fingerprint = Some("same".into());
        registry.insert(original.clone()).await;
        for id in [
            "user",
            "project",
            "type",
            "payload",
            "missing-1",
            "missing-2",
        ] {
            let mut candidate = original.clone();
            candidate.task_id = id.into();
            match id {
                "user" => candidate.user_id = "other".into(),
                "project" => candidate.project_id = "other".into(),
                "type" => candidate.task_type = "other".into(),
                "payload" => candidate.payload_fingerprint = Some("other".into()),
                _ => candidate.payload_fingerprint = None,
            }
            let result = registry
                .admit(&candidate, async { Ok::<_, ()>(()) })
                .await
                .unwrap();
            assert!(result.is_none());
        }
        assert_eq!(registry.revision(), 7);
    }

    #[tokio::test]
    async fn list_filters_before_limiting_and_breaks_ties_by_id() {
        let registry = TaskRegistry::new();
        let now = Utc::now();
        let mut records = Vec::new();
        for id in [
            "c",
            "b",
            "a",
            "older",
            "other-user",
            "other-project",
            "done",
            "running",
        ] {
            let mut task = record(id);
            task.updated_at = now;
            match id {
                "older" => task.updated_at -= chrono::Duration::seconds(1),
                "other-user" => task.user_id = "user-2".into(),
                "other-project" => task.project_id = "project-2".into(),
                "done" => task.status = TaskStatus::Completed,
                "running" => task.status = TaskStatus::Running,
                _ => {}
            }
            records.push(task);
        }
        registry.load_records(records).await;
        let statuses = [TaskStatus::Pending, TaskStatus::Completed];
        let list = |limit| {
            registry.list_for_user("user-1", Some("project-1"), Some(&statuses), true, limit)
        };
        assert!(list(Some(0)).await.is_empty());
        let ids = |rows: Vec<TaskRecord>| {
            rows.into_iter()
                .map(|task| task.task_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(list(Some(2)).await), ["a", "b"]);
        assert_eq!(ids(list(None).await), ["a", "b", "c", "older"]);
    }

    #[tokio::test]
    async fn prune_expires_only_terminal_tasks_with_known_completion_time() {
        let registry = TaskRegistry::new();
        let mut expired = record("expired");
        expired.status = TaskStatus::Failed;
        expired.completed_at = Some(Utc::now() - chrono::Duration::hours(3));
        let mut legacy = record("legacy");
        legacy.status = TaskStatus::Cancelled;
        legacy.updated_at = expired.completed_at.unwrap();
        registry.load_records(vec![expired, legacy]).await;
        registry.prune_old_tasks().await;

        assert!(registry.get("expired").await.is_none());
        assert!(registry.get("legacy").await.is_some());
        assert_eq!(registry.revision(), 2);
    }

    #[tokio::test]
    async fn prune_overflow_keeps_active_tasks_and_removes_oldest_completions() {
        let registry = TaskRegistry::new();
        let now = Utc::now();
        let mut pending = record("pending");
        pending.updated_at = now - chrono::Duration::hours(3);
        let mut running = record("running");
        running.status = TaskStatus::Running;
        running.updated_at = pending.updated_at;
        let mut records = vec![pending, running];
        for index in 0..MAX_TASKS {
            let mut task = record(&format!("done-{index}"));
            task.status = TaskStatus::Completed;
            task.completed_at = Some(now - chrono::Duration::seconds((MAX_TASKS - index) as i64));
            task.updated_at = now;
            records.push(task);
        }
        registry.load_records(records).await;
        registry.prune_old_tasks().await;

        assert!(registry.get("pending").await.is_some());
        assert!(registry.get("running").await.is_some());
        assert!(registry.get("done-0").await.is_none());
        assert!(registry.get("done-1").await.is_none());
        assert_eq!(registry.tasks.read().await.len(), MAX_TASKS);
        assert_eq!(registry.revision(), 2);
    }

    #[tokio::test]
    async fn prune_overflow_leaves_active_only_registry_unchanged() {
        let registry = TaskRegistry::new();
        let records = (0..=MAX_TASKS).map(|i| record(&i.to_string())).collect();
        registry.load_records(records).await;
        registry.prune_old_tasks().await;

        assert_eq!(registry.tasks.read().await.len(), MAX_TASKS + 1);
        assert_eq!(registry.revision(), 1);
    }

    #[tokio::test]
    async fn update_if_does_not_evaluate_callbacks_for_missing_task() {
        let registry = TaskRegistry::new();
        let predicate_calls = Arc::new(AtomicUsize::new(0));
        let updater_calls = Arc::new(AtomicUsize::new(0));

        let predicate_counter = Arc::clone(&predicate_calls);
        let updater_counter = Arc::clone(&updater_calls);
        let updated = registry
            .update_if(
                "missing",
                move |_| {
                    predicate_counter.fetch_add(1, Ordering::SeqCst);
                    true
                },
                move |_| {
                    updater_counter.fetch_add(1, Ordering::SeqCst);
                },
            )
            .await;

        assert!(updated.is_none());
        assert_eq!(predicate_calls.load(Ordering::SeqCst), 0);
        assert_eq!(updater_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn revision_advances_only_when_registry_state_changes() {
        let registry = TaskRegistry::new();
        assert_eq!(registry.revision(), 0);

        registry.insert(record("revision")).await;
        assert_eq!(registry.revision(), 1);

        assert!(registry
            .update_if("revision", |_| false, |_| {})
            .await
            .is_none());
        assert_eq!(registry.revision(), 1);

        assert!(registry
            .update("revision", |task| task.message = "saved".to_string())
            .await
            .is_some());
        assert_eq!(registry.revision(), 2);

        registry.load_records(vec![record("loaded")]).await;
        assert_eq!(registry.revision(), 3);

        registry.prune_old_tasks().await;
        assert_eq!(registry.revision(), 3);
    }

    #[tokio::test]
    async fn update_if_rejected_predicate_skips_updater_and_preserves_record() {
        let registry = TaskRegistry::new();
        let original = record("rejected");
        let original_updated_at = original.updated_at;
        registry.insert(original).await;
        let predicate_calls = Arc::new(AtomicUsize::new(0));
        let updater_calls = Arc::new(AtomicUsize::new(0));

        let predicate_counter = Arc::clone(&predicate_calls);
        let updater_counter = Arc::clone(&updater_calls);
        let updated = registry
            .update_if(
                "rejected",
                move |task| {
                    predicate_counter.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(task.status, TaskStatus::Pending);
                    false
                },
                move |task| {
                    updater_counter.fetch_add(1, Ordering::SeqCst);
                    task.status = TaskStatus::Running;
                },
            )
            .await;

        assert!(updated.is_none());
        assert_eq!(predicate_calls.load(Ordering::SeqCst), 1);
        assert_eq!(updater_calls.load(Ordering::SeqCst), 0);
        let preserved = registry.get("rejected").await.expect("preserved task");
        assert_eq!(preserved.status, TaskStatus::Pending);
        assert_eq!(preserved.updated_at, original_updated_at);
    }

    #[tokio::test]
    async fn update_if_accepted_predicate_runs_updater_once_and_returns_latest_record() {
        let registry = TaskRegistry::new();
        registry.insert(record("accepted")).await;
        let predicate_calls = Arc::new(AtomicUsize::new(0));
        let updater_calls = Arc::new(AtomicUsize::new(0));

        let predicate_counter = Arc::clone(&predicate_calls);
        let updater_counter = Arc::clone(&updater_calls);
        let updated = registry
            .update_if(
                "accepted",
                move |task| {
                    predicate_counter.fetch_add(1, Ordering::SeqCst);
                    task.status == TaskStatus::Pending
                },
                move |task| {
                    updater_counter.fetch_add(1, Ordering::SeqCst);
                    task.status = TaskStatus::Running;
                    task.message = "admitted".to_string();
                },
            )
            .await
            .expect("accepted update");

        assert_eq!(predicate_calls.load(Ordering::SeqCst), 1);
        assert_eq!(updater_calls.load(Ordering::SeqCst), 1);
        assert_eq!(updated.status, TaskStatus::Running);
        assert_eq!(updated.message, "admitted");
        let stored = registry.get("accepted").await.expect("stored task");
        assert_eq!(stored.status, updated.status);
        assert_eq!(stored.message, updated.message);
    }

    #[tokio::test]
    async fn update_if_serializes_competing_pending_admissions() {
        let registry = TaskRegistry::new();
        registry.insert(record("contended")).await;
        let barrier = Arc::new(Barrier::new(3));

        let first_registry = registry.clone();
        let first_barrier = Arc::clone(&barrier);
        let first = tokio::spawn(async move {
            first_barrier.wait().await;
            first_registry
                .update_if(
                    "contended",
                    |task| task.status == TaskStatus::Pending,
                    |task| task.status = TaskStatus::Running,
                )
                .await
                .is_some()
        });

        let second_registry = registry.clone();
        let second_barrier = Arc::clone(&barrier);
        let second = tokio::spawn(async move {
            second_barrier.wait().await;
            second_registry
                .update_if(
                    "contended",
                    |task| task.status == TaskStatus::Pending,
                    |task| task.status = TaskStatus::Running,
                )
                .await
                .is_some()
        });

        barrier.wait().await;
        let admitted = usize::from(first.await.expect("first admission task"))
            + usize::from(second.await.expect("second admission task"));

        assert_eq!(admitted, 1);
        assert_eq!(
            registry
                .get("contended")
                .await
                .expect("contended task")
                .status,
            TaskStatus::Running
        );
    }
}
