use chrono::{DateTime, Duration as ChronoDuration, NaiveDateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, DatabaseConnection, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};
use serde_json::{json, Value};

use super::owned_task_read_state_owner::OwnedBatchGenerationTaskReadState as ReadState;
use crate::models::{analysis_task, batch_generation_snapshot, batch_generation_task};
use crate::services::chapters::analysis::runtime::query_owner::recover_analysis_in_transaction;
use crate::services::chapters::generation::runtime::snapshot_persistence_owner::{
    load_chapter_generation_snapshot, load_chapter_generation_snapshot_map,
};
use crate::services::chapters::task_status::ChapterTaskStatus;

const RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES: i64 = 15;
const PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES: i64 = 3;

// 任务入库与进程内派发之间可能崩溃。只收敛未领取的超时任务，
// 不自动重放模型请求，也不把正在等待模型的运行者当作孤儿。
pub(crate) async fn monitor_pending_chapters(db: DatabaseConnection) {
    let mut cursor = None;
    loop {
        match expire_pending_page(&db, cursor.as_deref()).await {
            Ok((next, expired)) => {
                cursor = next;
                if expired > 0 {
                    tracing::warn!(expired, "chapter tasks expired before execution");
                }
            }
            Err(_) => tracing::warn!("pending chapter task scan failed; will retry"),
        }
        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    }
}

pub(super) async fn expire_pending_page(
    db: &DatabaseConnection,
    after: Option<&str>,
) -> Result<(Option<String>, usize), String> {
    use batch_generation_task::Column;
    const PAGE_SIZE: u64 = 64;
    let cutoff = Utc::now().naive_utc()
        - ChronoDuration::minutes(PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES);
    let mut query = batch_generation_task::Entity::find()
        .filter(Column::Status.eq(ChapterTaskStatus::PENDING))
        // 历史任务可能只在快照中有排队时间。无任何时间依据时由共用的超时判断跳过。
        .filter(
            Condition::any()
                .add(Column::CreatedAt.lt(cutoff))
                .add(Column::CreatedAt.is_null()),
        );
    if let Some(id) = after {
        query = query.filter(Column::Id.gt(id));
    }
    let tasks = query
        .order_by_asc(Column::Id)
        .limit(PAGE_SIZE)
        .all(db)
        .await
        .map_err(|e| e.to_string())?;
    let ids: Vec<_> = tasks.iter().map(|task| task.id.clone()).collect();
    let next = if ids.len() == PAGE_SIZE as usize {
        ids.last().cloned()
    } else {
        None
    };
    let mut snapshots = load_chapter_generation_snapshot_map(db, &ids).await?;
    let mut expired = 0;
    for (task_id, task) in ids.iter().zip(tasks) {
        let snapshot = snapshots.remove(task_id);
        match recover_generation_task_if_needed_with_snapshot(db, task, snapshot).await {
            Ok((_, true)) => expired += 1,
            Ok((_, false)) => {}
            Err(_) => tracing::warn!(task_id, "could not reconcile a pending chapter task"),
        }
    }
    Ok((next, expired))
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
            (now - last_activity
                > ChronoDuration::minutes(RUNNING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES))
            .then(|| "任务超时（超过15分钟未完成，已自动恢复）".to_string())
        }
        ChapterTaskStatus::PENDING => {
            // 恢复沿用原任务 ID 和创建时间，快照记录本轮重新排队的时间。
            let queued_at = task
                .created_at
                .max(snapshot.and_then(|row| row.updated_at))?;
            (now - queued_at > ChronoDuration::minutes(PENDING_TASK_AUTO_RECOVERY_TIMEOUT_MINUTES))
                .then(|| "任务启动超时（超过3分钟未启动，已自动恢复）".to_string())
        }
        _ => None,
    }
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
    use analysis_task::Column;
    let pending = analysis_task::Entity::find_by_id(analysis_id)
        .filter(Column::Status.eq("pending"))
        .filter(Column::ChapterId.eq(chapter_id))
        .filter(Column::UserId.eq(&batch.user_id))
        .filter(Column::ProjectId.eq(&batch.project_id));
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
    // 等锁期间可能已领取或重新排队。即使不执行超时迁移，也不能拼接锁前的旧快照。
    let latest = load_chapter_generation_snapshot(&tx, &task.id).await?;
    if current.status != task.status {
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
    tracing::warn!(task_id = %updated.id, previous_status = %task.status, "章节生成任务已超时，保留检查点等待恢复");
    Ok((ReadState::from_parts(updated, latest), true))
}

pub(crate) async fn recover_generation_task_if_needed(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
) -> Result<(ReadState, bool), String> {
    let snapshot = load_chapter_generation_snapshot(db, &task.id).await?;
    recover_generation_task_if_needed_with_snapshot(db, task, snapshot).await
}

// 单章和批量查询保持调用方的任务顺序，只对疑似超时的任务单独加锁复核。
pub(crate) async fn load_active_generation_task_states(
    db: &DatabaseConnection,
    tasks: Vec<batch_generation_task::Model>,
) -> Result<Vec<ReadState>, String> {
    let ids: Vec<_> = tasks.iter().map(|task| task.id.clone()).collect();
    let mut snapshots = load_chapter_generation_snapshot_map(db, &ids).await?;
    let mut active = Vec::with_capacity(tasks.len());
    for task in tasks {
        let snapshot = snapshots.remove(&task.id);
        let (state, _) =
            recover_generation_task_if_needed_with_snapshot(db, task, snapshot).await?;
        if ChapterTaskStatus::ACTIVE.contains(&state.task().status.as_str()) {
            active.push(state);
        }
    }
    Ok(active)
}
