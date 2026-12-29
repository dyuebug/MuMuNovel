use chrono::{DateTime, Duration as ChronoDuration, NaiveDateTime, Utc};
use sea_orm::{
    sea_query::{LockBehavior, LockType},
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseBackend, DatabaseConnection,
    DatabaseTransaction, EntityTrait, FromQueryResult, IdenStatic, QueryFilter, QueryOrder,
    QueryResult, QuerySelect, QueryTrait, Select, SelectA, TransactionTrait,
};
use serde_json::{json, Value};

use super::owned_task_read_state_owner::{
    has_recent_analysis_heartbeat, load_analysis_heartbeats, task_snapshot_query,
    OwnedBatchGenerationTaskReadState as ReadState, OwnedBatchGenerationTaskSources,
};
use crate::models::{analysis_task, batch_generation_snapshot, batch_generation_task};
use crate::services::chapters::analysis::analyze::AnalysisTaskIdentity;
use crate::services::chapters::analysis::runtime::query_owner::{
    overdue_analysis_cutoff, pending_analysis_cutoff, recover_analysis_in_transaction,
    recover_locked_analysis, RUNNING_ANALYSIS_TIMEOUT_MINUTES,
};
use crate::services::chapters::generation::runtime::snapshot_persistence_owner::load_chapter_generation_snapshot;
use crate::services::chapters::task_status::ChapterTaskStatus;

const RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES: i64 = 15;
const PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES: i64 = 3;
const PAGE_SIZE: u64 = 64;

// 任务入库与进程内派发之间可能崩溃。只收敛未领取的超时任务，
// 不自动重放模型请求，也不把正在等待模型的运行者当作孤儿。
pub(crate) async fn monitor_chapter_tasks(db: DatabaseConnection) {
    let mut pending_cursor = None;
    let mut analysis_cursor = None;
    let mut running_cursor = None;
    let mut running_analysis_cursor = None;
    loop {
        match expire_pending_page(&db, pending_cursor.as_deref()).await {
            Ok(page) => {
                page.report("generation");
                pending_cursor = page.next;
            }
            Err(_) => tracing::warn!("pending chapter task scan failed; will retry"),
        }
        match expire_pending_analysis_page(&db, analysis_cursor.as_deref()).await {
            Ok(page) => {
                page.report("analysis");
                analysis_cursor = page.next;
            }
            Err(_) => tracing::warn!("pending chapter analysis scan failed; will retry"),
        }
        match observe_running_page(&db, running_cursor.as_deref()).await {
            Ok(page) => {
                page.report("generation");
                running_cursor = page.next;
            }
            Err(_) => tracing::warn!("running chapter task scan failed; will retry"),
        }
        match observe_running_analysis_page(&db, running_analysis_cursor.as_deref()).await {
            Ok(page) => {
                page.report("analysis");
                running_analysis_cursor = page.next;
            }
            Err(_) => tracing::warn!("running chapter analysis scan failed; will retry"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(in crate::services::chapters) struct PendingScanPage {
    pub next: Option<String>,
    pub expired: usize,
    pub undated: usize,
    pub unreadable: usize,
    pub failed: usize,
    pub deferred: usize,
}

impl PendingScanPage {
    fn record<E>(&mut self, id: &str, result: Result<bool, E>) {
        match result {
            Ok(true) => self.expired += 1,
            Ok(false) => self.deferred += 1,
            Err(_) => {
                self.failed += 1;
                tracing::warn!(task_id = id, "could not reconcile a pending chapter task");
            }
        }
    }

    fn report(&self, kind: &str) {
        if self.expired > 0 {
            tracing::warn!(
                kind,
                expired = self.expired,
                "chapter tasks expired before execution"
            );
        }
        if self.undated + self.unreadable + self.failed + self.deferred > 0 {
            tracing::warn!(
                kind,
                undated = self.undated,
                unreadable = self.unreadable,
                failed = self.failed,
                deferred = self.deferred,
                "pending chapter task scan skipped records"
            );
        }
    }
}

fn lock_for_scan<E: EntityTrait>(db: &DatabaseConnection, query: Select<E>) -> Select<E> {
    if db.get_database_backend() == DatabaseBackend::Postgres {
        query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked)
    } else {
        query.lock_exclusive()
    }
}

async fn load_analysis_page(
    db: &impl ConnectionTrait,
    mut query: Select<analysis_task::Entity>,
    after: Option<&str>,
) -> Result<(Vec<QueryResult>, Option<String>), sea_orm::DbErr> {
    use analysis_task::Column;
    if let Some(id) = after {
        query = query.filter(Column::Id.gt(id));
    }
    let query = query.order_by_asc(Column::Id).limit(PAGE_SIZE);
    let rows = db.query_all(query.build(db.get_database_backend())).await?;
    let next = next_scan_cursor(&rows, "")?;
    Ok((rows, next))
}

pub(in crate::services::chapters) async fn expire_pending_analysis_page(
    db: &DatabaseConnection,
    after: Option<&str>,
) -> Result<PendingScanPage, sea_orm::DbErr> {
    use analysis_task::Column;
    let cutoff = pending_analysis_cutoff(Utc::now().naive_utc());
    let query = analysis_task::Entity::find()
        .filter(Column::Status.eq("pending"))
        .filter(
            Condition::any()
                .add(Column::CreatedAt.lt(cutoff))
                .add(Column::CreatedAt.is_null()),
        );
    let (rows, next) = load_analysis_page(db, query, after).await?;
    let mut page = PendingScanPage {
        next,
        ..Default::default()
    };
    for row in rows {
        let Ok(task) = analysis_task::Model::from_query_result(&row, "") else {
            page.unreadable += 1;
            continue;
        };
        if task.created_at.is_none() {
            page.undated += 1;
            continue;
        }
        page.record(&task.id, expire_unclaimed_analysis(db, &task).await);
    }
    Ok(page)
}

async fn expire_unclaimed_analysis(
    db: &DatabaseConnection,
    task: &analysis_task::Model,
) -> Result<bool, sea_orm::DbErr> {
    // 领取按批次 → 分析加锁。这里仅锁仍在排队的分析，不能反向锁批次或回收已领取的任务。
    let tx = db.begin().await?;
    let query = analysis_task::Entity::find()
        .filter(AnalysisTaskIdentity::from(task).condition())
        .filter(analysis_task::Column::Status.eq("pending"));
    let Some(current) = lock_for_scan(db, query).one(&tx).await? else {
        return Ok(false);
    };
    let (_, expired) = recover_locked_analysis(&tx, current, Utc::now().naive_utc()).await?;
    tx.commit().await?;
    Ok(expired)
}

async fn load_scan_page(
    db: &DatabaseConnection,
    mut query: Select<batch_generation_task::Entity>,
    after: Option<&str>,
) -> Result<(Vec<QueryResult>, Option<String>), String> {
    use batch_generation_task::Column;
    if let Some(id) = after {
        query = query.filter(Column::Id.gt(id));
    }
    let query = query.order_by_asc(Column::Id).limit(PAGE_SIZE);
    let rows = db
        .query_all(task_snapshot_query(db, query))
        .await
        .map_err(|e| e.to_string())?;
    let next = next_scan_cursor(&rows, SelectA.as_str()).map_err(|e| e.to_string())?;
    Ok((rows, next))
}

// 即使最后一条记录解码失败，也按原始页尾继续扫描。
fn next_scan_cursor(rows: &[QueryResult], prefix: &str) -> Result<Option<String>, sea_orm::DbErr> {
    rows.last()
        .filter(|_| rows.len() == PAGE_SIZE as usize)
        .map(|last| last.try_get(prefix, "id"))
        .transpose()
}

#[derive(Debug, Default)]
pub(in crate::services::chapters) struct RunningScanPage {
    pub next: Option<String>,
    pub inactive: usize,
    pub sample_inactive_task_id: Option<String>,
    pub undated: usize,
    pub unreadable: usize,
}

impl RunningScanPage {
    fn record_inactive(&mut self, id: String) {
        self.inactive += 1;
        self.sample_inactive_task_id.get_or_insert(id);
    }

    fn report(&self, kind: &str) {
        if self.inactive + self.undated + self.unreadable > 0 {
            tracing::warn!(
                kind,
                inactive = self.inactive,
                sample_inactive_task_id = self.sample_inactive_task_id.as_deref(),
                undated = self.undated,
                unreadable = self.unreadable,
                "running chapter task scan found missing or stale activity"
            );
        }
    }
}

pub(in crate::services::chapters) async fn observe_running_analysis_page(
    db: &DatabaseConnection,
    after: Option<&str>,
) -> Result<RunningScanPage, sea_orm::DbErr> {
    use analysis_task::Column;
    let tx = db.begin().await?;
    // 分页和关联快照要看到同一个提交版本。普通读不等待正在更新的分析行或批次行。
    if db.get_database_backend() == DatabaseBackend::Postgres {
        tx.execute_unprepared("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .await?;
    }
    let now = Utc::now().naive_utc();
    let cutoff = now - ChronoDuration::minutes(RUNNING_ANALYSIS_TIMEOUT_MINUTES);
    // 仅预筛最短期限。重试窗口和未来心跳按前台规则复核，缺少领取时间单列。
    let no_recent_heartbeat = Condition::any()
        .add(Column::HeartbeatAt.is_null())
        .add(Column::HeartbeatAt.lt(cutoff))
        .add(Column::HeartbeatAt.gt(now));
    let possibly_inactive = Condition::all()
        .add(Column::StartedAt.lt(cutoff))
        .add(no_recent_heartbeat);
    let query = analysis_task::Entity::find()
        .filter(Column::Status.eq("running"))
        .filter(
            Condition::any()
                .add(Column::StartedAt.is_null())
                .add(possibly_inactive),
        );
    let (rows, next) = load_analysis_page(&tx, query, after).await?;
    // 首次查询取得数据库快照前仍可能提交心跳，复核时不能将其误判为未来时间。
    let now = now.max(Utc::now().naive_utc());
    let mut page = RunningScanPage {
        next,
        ..Default::default()
    };
    let mut candidates = Vec::new();
    for row in rows {
        let Ok(task) = analysis_task::Model::from_query_result(&row, "") else {
            page.unreadable += 1;
            continue;
        };
        if task.started_at.is_none() {
            page.undated += 1;
        } else if let Some(cutoff) = overdue_analysis_cutoff(&task, now) {
            candidates.push((task, cutoff));
        }
    }
    let batches = load_analysis_heartbeats(&tx, candidates.iter().map(|(task, _)| task)).await?;
    tx.commit().await?;
    for (task, cutoff) in candidates {
        match has_recent_analysis_heartbeat(&batches, &task, cutoff, now) {
            Ok(true) => {}
            Ok(false) => page.record_inactive(task.id),
            Err(_) => page.unreadable += 1,
        }
    }
    Ok(page)
}

// 执行权轮询只读数据库。无持久化进度可能是模型仍未返回，后台不能据此撤销执行权。
pub(super) async fn observe_running_page(
    db: &DatabaseConnection,
    after: Option<&str>,
) -> Result<RunningScanPage, String> {
    use batch_generation_snapshot::Column::UpdatedAt;
    use batch_generation_task::Column;
    let cutoff = running_cutoff(Utc::now().naive_utc());
    let query = batch_generation_task::Entity::find()
        .filter(Column::Status.eq(ChapterTaskStatus::RUNNING))
        .filter(
            Condition::any()
                .add(Column::StartedAt.lt(cutoff))
                .add(Column::StartedAt.is_null()),
        )
        .filter(
            Condition::any()
                .add(UpdatedAt.lt(cutoff))
                .add(UpdatedAt.is_null()),
        );
    let (rows, next) = load_scan_page(db, query, after).await?;
    let mut page = RunningScanPage {
        next,
        ..Default::default()
    };
    for row in rows {
        let Ok(sources) = OwnedBatchGenerationTaskSources::from_row(&row) else {
            page.unreadable += 1;
            continue;
        };
        let (task, snapshot) = sources.into_parts();
        match resolve_running_task_last_activity_at(&task, snapshot.as_ref()) {
            None => page.undated += 1,
            Some(last) if last < cutoff => page.record_inactive(task.id),
            Some(_) => {}
        }
    }
    Ok(page)
}

pub(super) async fn expire_pending_page(
    db: &DatabaseConnection,
    after: Option<&str>,
) -> Result<PendingScanPage, String> {
    use batch_generation_task::Column;
    let cutoff = pending_cutoff(Utc::now().naive_utc());
    let query = batch_generation_task::Entity::find()
        .filter(Column::Status.eq(ChapterTaskStatus::PENDING))
        // 历史任务可能只在快照中有排队时间。
        .filter(
            Condition::any()
                .add(Column::CreatedAt.lt(cutoff))
                .add(Column::CreatedAt.is_null()),
        );
    let (rows, next) = load_scan_page(db, query, after).await?;
    let mut page = PendingScanPage {
        next,
        ..Default::default()
    };
    for row in rows {
        let Ok(sources) = OwnedBatchGenerationTaskSources::from_row(&row) else {
            page.unreadable += 1;
            continue;
        };
        let (task, snapshot) = sources.into_parts();
        let Some(queued_at) = pending_queued_at(&task, snapshot.as_ref()) else {
            page.undated += 1;
            continue;
        };
        if queued_at >= cutoff {
            continue;
        }
        page.record(&task.id, expire_pending_candidate(db, &task).await);
    }
    Ok(page)
}

// 后台逐条处理，跳过被其他事务占用或已不属于本轮候选的任务，游标回绕后再检查。
async fn expire_pending_candidate(
    db: &DatabaseConnection,
    task: &batch_generation_task::Model,
) -> Result<bool, String> {
    use batch_generation_task::Column;
    let tx = db.begin().await.map_err(|e| e.to_string())?;
    let query = super::owned_task_query(&task.id, &task.user_id)
        .filter(Column::ProjectId.eq(&task.project_id))
        .filter(Column::Status.eq(ChapterTaskStatus::PENDING));
    let Some(current) = lock_for_scan(db, query)
        .one(&tx)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(false);
    };
    let (_, expired) = recover_locked_task(tx, current, &task.status).await?;
    Ok(expired)
}

pub(crate) fn build_batch_generation_task_recovery_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_read_context_service::task_recovery_owner",
        "scope": "task_recovery_owner",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/read_context.rs",
            "backend-rs/src/services/chapters/batch_generation/read_context/task_recovery_owner.rs"
        ],
        "behavior_contract": {
            "entrypoints": [
                "resolve_generation_task_auto_recovery_error",
                "resolve_generation_task_auto_recovery_error_with_snapshot",
                "recover_generation_task_if_needed_with_snapshot",
                "recover_generation_task_if_needed"
            ],
            "running_timeout_minutes": RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES,
            "pending_timeout_minutes": PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES,
            "mutated_task_fields": [
                "status=failed",
                "error_message",
                "completed_at"
            ],
            "running_timeout_basis": "latest snapshot/runtime heartbeat, falling back to task.started_at",
            "error_messages": [
                "任务超时（超过15分钟未完成，已自动恢复）",
                "任务启动超时（超过3分钟未启动，已自动恢复）"
            ]
        },
        "validation_boundary": [
            "cargo test chapter_batch_generation_read_context_service",
            "cargo check --manifest-path backend-rs/Cargo.toml"
        ],
        "service_runtime_closeout_status": {
            "owner_profile": "phase5-batch-generation-owner",
            "batch_generation_manifest_probe_count": 11,
            "rust_manifest_probe_count": 11,
            "python_fallback_probe_count": 0,
            "recovery_error_owner": "resolve_generation_task_auto_recovery_error",
            "recovery_mutation_owner": "recover_generation_task_if_needed",
            "running_timeout_minutes": RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES,
            "pending_timeout_minutes": PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES,
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "batch-generation task-recovery source-map package deleted; surviving Python closeout work is now limited to shared batch-generation-task schema/runtime/API/test-support packages",
            "status": "rust_batch_generation_task_recovery_owner_source_map_deleted"
        },
        "shared_schema_hold_status": {
            "batch_generation_task_model": "shared_python_runtime_api_and_test_support_reference",
            "default_python_module_consumers": [
                "backend/tests/test_support/database_test_support.py",
                "backend/tests/test_support/task_system/snapshot_runtime_persistence.py"
            ],
            "dedicated_python_regression_surfaces": [
                "backend/tests/test_api/test_chapters.py",
                "backend/tests/test_api/test_chapters_batch_generation.py",
                "backend/tests/test_api/test_chapters_batch_status_resume.py"
            ],
            "test_support_consumers": [
                "backend/tests/test_support/batch_generation_status_read_owner_test_adapter.py",
                "backend/tests/test_support/batch_generation_orchestration_test_adapter.py",
                "backend/tests/test_support/batch_generation_route_test_adapter.py"
            ],
            "physical_closeout_ready": false
        },
        "rollback_boundary": "batch_generation_package_query_source_map"
    })
}

#[allow(dead_code)]
pub(crate) fn resolve_generation_task_auto_recovery_error(
    task: &batch_generation_task::Model,
    now: NaiveDateTime,
) -> Option<String> {
    resolve_generation_task_auto_recovery_error_with_snapshot(task, None, now)
}

pub(crate) fn resolve_generation_task_auto_recovery_error_with_snapshot(
    task: &batch_generation_task::Model,
    snapshot: Option<&batch_generation_snapshot::Model>,
    now: NaiveDateTime,
) -> Option<String> {
    match task.status.as_str() {
        ChapterTaskStatus::RUNNING => {
            let last_activity = resolve_running_task_last_activity_at(task, snapshot)?;
            (last_activity < running_cutoff(now))
                .then(|| "任务超时（超过15分钟未完成，已自动恢复）".to_string())
        }
        ChapterTaskStatus::PENDING => {
            let queued_at = pending_queued_at(task, snapshot)?;
            (queued_at < pending_cutoff(now))
                .then(|| "任务启动超时（超过3分钟未启动，已自动恢复）".to_string())
        }
        _ => None,
    }
}

fn running_cutoff(now: NaiveDateTime) -> NaiveDateTime {
    now - ChronoDuration::minutes(RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES)
}

fn pending_cutoff(now: NaiveDateTime) -> NaiveDateTime {
    now - ChronoDuration::minutes(PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES)
}

fn pending_queued_at(
    task: &batch_generation_task::Model,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Option<NaiveDateTime> {
    // 恢复沿用原任务 ID 和创建时间，快照记录本轮重新排队的时间。
    task.created_at.max(snapshot.and_then(|row| row.updated_at))
}

fn resolve_running_task_last_activity_at(
    task: &batch_generation_task::Model,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Option<NaiveDateTime> {
    [
        snapshot.and_then(|item| item.updated_at),
        snapshot
            .and_then(|item| item.workflow_runtime_state.as_ref())
            .and_then(runtime_state_updated_at),
        task.started_at,
    ]
    .into_iter()
    .flatten()
    .max()
}

fn runtime_state_updated_at(value: &Value) -> Option<NaiveDateTime> {
    value
        .get("updated_at")
        .and_then(Value::as_str)
        .and_then(|value| DateTime::parse_from_rfc3339(value).ok())
        .map(|value| value.naive_utc())
}

// 只处理检查点明确关联、尚未领取的分析。运行中的分析有独立的超时和提交保护。
async fn recover_pending_analysis(
    tx: &sea_orm::DatabaseTransaction,
    batch: &batch_generation_task::Model,
    state: &Value,
    now: NaiveDateTime,
) -> Result<(), String> {
    let (Some(chapter_id), Some(analysis_id)) = (
        batch.current_chapter_id.as_deref(),
        state["analysis_task_id"].as_str(),
    ) else {
        return Ok(());
    };
    if state["last_event"] != "analysis_started"
        || state["analysis_started_chapter_id"] != chapter_id
    {
        return Ok(());
    }
    let identity = AnalysisTaskIdentity {
        task_id: analysis_id,
        user_id: &batch.user_id,
        project_id: &batch.project_id,
        chapter_id,
    };
    let pending = analysis_task::Entity::find()
        .filter(identity.condition())
        .filter(analysis_task::Column::Status.eq("pending"));
    recover_analysis_in_transaction(tx, pending, now)
        .await
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub(crate) async fn recover_generation_task_if_needed_with_snapshot(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
    snapshot: Option<batch_generation_snapshot::Model>,
) -> Result<(ReadState, bool), String> {
    if resolve_generation_task_auto_recovery_error_with_snapshot(
        &task,
        snapshot.as_ref(),
        Utc::now().naive_utc(),
    )
    .is_none()
    {
        return Ok((ReadState::from_parts(task, snapshot), false));
    }

    // 读取与超时处理之间可能发生了提交、取消或恢复。按写入方的顺序先锁任务再读快照。
    let tx = db.begin().await.map_err(|e| e.to_string())?;
    let current = batch_generation_task::Entity::find_by_id(&task.id)
        .lock_exclusive()
        .one(&tx)
        .await
        .map_err(|e| e.to_string())?
        .filter(|row| row.user_id == task.user_id && row.project_id == task.project_id)
        .ok_or_else(|| "Generation task no longer available".to_string())?;
    recover_locked_task(tx, current, &task.status).await
}

async fn recover_locked_task(
    tx: DatabaseTransaction,
    current: batch_generation_task::Model,
    previous_status: &str,
) -> Result<(ReadState, bool), String> {
    // 等锁期间可能已领取或重新排队。即使不执行超时迁移，也不能拼接锁前的旧快照。
    let latest = load_chapter_generation_snapshot(&tx, &current.id).await?;
    if current.status != previous_status {
        return Ok((ReadState::from_parts(current, latest), false));
    }
    let now = Utc::now().naive_utc();
    let Some(error_message) =
        resolve_generation_task_auto_recovery_error_with_snapshot(&current, latest.as_ref(), now)
    else {
        return Ok((ReadState::from_parts(current, latest), false));
    };
    if current.status == ChapterTaskStatus::RUNNING {
        if let Some(state) = latest
            .as_ref()
            .and_then(|row| row.workflow_runtime_state.as_ref())
        {
            recover_pending_analysis(&tx, &current, state, now).await?;
        }
    }
    let mut active: batch_generation_task::ActiveModel = current.into();
    active.status = sea_orm::Set(ChapterTaskStatus::FAILED.to_string());
    active.error_message = sea_orm::Set(Some(error_message));
    active.completed_at = sea_orm::Set(Some(now));

    let updated = active
        .update(&tx)
        .await
        .map_err(|error| error.to_string())?;
    tx.commit().await.map_err(|error| error.to_string())?;
    tracing::warn!(task_id = %updated.id, previous_status, "章节生成任务已超时，保留检查点等待恢复");
    Ok((ReadState::from_parts(updated, latest), true))
}

#[cfg(test)]
pub(crate) async fn recover_generation_task_if_needed(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
) -> Result<(ReadState, bool), String> {
    let snapshot = load_chapter_generation_snapshot(db, &task.id).await?;
    recover_generation_task_if_needed_with_snapshot(db, task, snapshot).await
}
