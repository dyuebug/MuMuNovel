use crate::models::{batch_generation_snapshot, batch_generation_task};
use crate::services::chapters::task_status::ChapterTaskStatus;
use crate::tasks::batch_capacity::{self, AdmissionError};
use chrono::{NaiveDateTime, Utc};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    Set, TransactionTrait,
};
use serde_json::{json, Value};

use crate::services::chapters::generation::runtime::snapshot_persistence_owner::{
    build_chapter_generation_snapshot_owner_contract, merge_chapter_generation_runtime_state,
    persist_chapter_generation_runtime_snapshot, upsert_chapter_generation_runtime_snapshot,
    ChapterGenerationSnapshotWriteMode,
};

use super::{chapter_commit, BatchGenerationRuntimePersistencePlan};
use crate::services::chapters::single_generation::runtime_state::chapter_commit as single_commit;

pub(crate) fn build_batch_generation_runtime_snapshot_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_runtime_state_service::runtime_snapshot_merge_write_projection",
        "scope": "runtime_state_merge_snapshot_upsert_and_runtime_persistence_write_handoff",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_snapshot_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/startup_and_command_projection_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_driver_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/retry_routing_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/follow_up_analysis_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_persistence_owner.rs"
        ],
        "behavior_contract": {
            "runtime_state_entrypoints": [
                "merge_batch_generation_runtime_state",
                "project_merged_batch_generation_runtime_state"
            ],
            "snapshot_write_entrypoints": [
                "upsert_batch_generation_runtime_snapshot",
                "persist_batch_generation_runtime_plan"
            ],
            "state_contract": {
                "merge_owner": "batch runtime-state patch projection still reuses the shared snapshot merge semantics without changing field precedence",
                "upsert_owner": "runtime-state snapshot writes still use current UTC timestamp and shared chapter-generation snapshot persistence path",
                "persistence_handoff_owner": "runtime persistence plan execution stays fire-and-forget from higher-level runtime/retry/follow-up owners"
            }
        },
        "active_consumers": [
            "chapter_batch_generation_runtime_state_service::startup_and_command_projection_owner",
            "chapter_batch_generation_runtime_state_service::runtime_driver_owner",
            "chapter_batch_generation_runtime_state_service::retry_routing_owner",
            "chapter_batch_generation_runtime_state_service::follow_up_analysis_owner",
            "chapter_batch_generation_runtime_state_service::runtime_persistence_owner"
        ],
        "snapshot_persistence_owner_contract": build_chapter_generation_snapshot_owner_contract(),
        "validation_boundary": [
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test chapter_batch_generation_resume_task_command_service",
            "cargo test api::system::health",
            "cargo check"
        ],
        "rollback_boundary": {
            "source_map_policy": "batch_generation_runtime_snapshot_owner_is_rust_only_and_surviving_snapshot_runtime_surfaces_are_tracked_by_external_persistence_contracts",
            "runtime_state_keys": [
                "checkpoint",
                "candidate_gateway",
                "latest_quality_metrics",
                "quality_metrics_history",
                "quality_metrics_summary",
                "active_story_repair_payload",
                "quality_history_context"
            ],
            "delete_or_freeze_requires": "same_round_rollback_policy_and_active_runtime_snapshot_smoke"
        }
    })
}

pub(crate) fn merge_batch_generation_runtime_state(
    current_workflow_runtime_state: Option<Value>,
    incoming_workflow_runtime_state: Value,
) -> Value {
    merge_chapter_generation_runtime_state(
        current_workflow_runtime_state,
        incoming_workflow_runtime_state,
    )
}

#[cfg(test)]
pub(crate) fn project_merged_batch_generation_runtime_state(
    current_workflow_runtime_state: Option<&Value>,
    incoming_workflow_runtime_state: &Value,
) -> Value {
    merge_batch_generation_runtime_state(
        current_workflow_runtime_state.cloned(),
        incoming_workflow_runtime_state.clone(),
    )
}

/// 仅用于没有伴随任务更新的进度通知，与取消、完成采用相同的加锁顺序。
pub(super) async fn persist_running_snapshot(
    db: &DatabaseConnection,
    attempt: &super::chapter_commit::ChapterAttempt<'_>,
    patch: Value,
) -> Result<(), String> {
    let txn = attempt.begin_progress(db).await?;
    let snapshot = super::load_chapter_generation_snapshot(&txn, attempt.task_id).await?;
    chapter_commit::verify_generation_stage(snapshot.as_ref())?;
    upsert_batch_generation_runtime_snapshot(&txn, attempt.task_id, patch).await?;
    txn.commit().await.map_err(|error| error.to_string())
}

pub(crate) async fn upsert_batch_generation_runtime_snapshot(
    db: &impl ConnectionTrait,
    task_id: &str,
    workflow_runtime_state: Value,
) -> Result<batch_generation_snapshot::Model, String> {
    upsert_chapter_generation_runtime_snapshot(
        db,
        task_id,
        workflow_runtime_state,
        Utc::now().naive_utc(),
    )
    .await
}

pub(crate) async fn persist_batch_generation_runtime_plan(
    db: &DatabaseConnection,
    task_id: &str,
    persistence_plan: BatchGenerationRuntimePersistencePlan,
) {
    if persistence_plan.persist(db, task_id).await.is_err() {
        tracing::warn!("批量生成终态写入失败或任务已结束");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationTaskPersistenceSeed {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) user_id: String,
    pub(crate) start_chapter_number: i32,
    pub(crate) chapter_count: i32,
    pub(crate) chapter_ids: Value,
    pub(crate) style_id: Option<i32>,
    pub(crate) target_word_count: i32,
    pub(crate) enable_analysis: bool,
    pub(crate) total_chapters: i32,
    pub(crate) current_chapter_id: Option<String>,
    pub(crate) current_chapter_number: Option<i32>,
    pub(crate) max_retries: i32,
}

impl BatchGenerationTaskPersistenceSeed {
    pub(crate) fn into_active_model(
        self,
        now: NaiveDateTime,
    ) -> batch_generation_task::ActiveModel {
        batch_generation_task::ActiveModel {
            id: Set(self.id),
            project_id: Set(self.project_id),
            user_id: Set(self.user_id),
            start_chapter_number: Set(self.start_chapter_number),
            chapter_count: Set(self.chapter_count),
            chapter_ids: Set(self.chapter_ids),
            style_id: Set(self.style_id),
            target_word_count: Set(self.target_word_count),
            enable_analysis: Set(self.enable_analysis),
            status: Set(ChapterTaskStatus::PENDING.to_string()),
            total_chapters: Set(self.total_chapters),
            completed_chapters: Set(0),
            failed_chapters: Set(json!([])),
            current_chapter_id: Set(self.current_chapter_id),
            current_chapter_number: Set(self.current_chapter_number),
            current_retry_count: Set(0),
            max_retries: Set(self.max_retries),
            created_at: Set(Some(now)),
            started_at: Set(None),
            completed_at: Set(None),
            error_message: Set(None),
        }
    }
}

/// 同一任务恢复后会再次进入 pending。只有本次入队提交的派发才能领取。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct QueuedGeneration {
    pub(crate) task_id: String,
    dispatch_id: String,
    // 仅在本次派发内保存预检依据。旧快照的缺省字段与显式 null 等价。
    pub(super) batch_commit: Value,
    last_completed: Value,
}

impl QueuedGeneration {
    pub(crate) const KEY: &'static str = "generation_dispatch_id";

    fn new(task_id: &str, state: &Value) -> Self {
        Self {
            task_id: task_id.to_owned(),
            dispatch_id: uuid::Uuid::new_v4().to_string(),
            batch_commit: state[chapter_commit::KEY].clone(),
            last_completed: state[chapter_commit::LAST_COMPLETED].clone(),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(task_id: &str) -> Self {
        Self::new(task_id, &Value::Null)
    }

    fn matches_position(&self, state: &Value) -> bool {
        self.batch_commit == state[chapter_commit::KEY]
            && self.last_completed == state[chapter_commit::LAST_COMPLETED]
    }

    // 原因仅用于运行日志，不把派发标识、正文凭据或快照内容带出事务。
    pub(super) fn check_dispatch(&self, state: Option<&Value>) -> Result<(), &'static str> {
        let state = state
            .filter(|state| state.is_object())
            .ok_or("invalid_snapshot")?;
        let dispatch_id = state[Self::KEY]
            .as_str()
            .filter(|id| !id.trim().is_empty())
            .ok_or("invalid_dispatch_id")?;
        if dispatch_id != self.dispatch_id {
            return Err("dispatch_mismatch");
        }
        if !self.matches_position(state) {
            return Err("checkpoint_changed");
        }
        Ok(())
    }

    // 先锁任务，与取消和恢复保持相同的锁顺序。
    pub(crate) async fn matches_snapshot(
        &self,
        txn: &sea_orm::DatabaseTransaction,
    ) -> Result<bool, String> {
        let snapshot = super::load_chapter_generation_snapshot(txn, &self.task_id)
            .await
            .inspect_err(|_| {
                tracing::warn!(task_id = %self.task_id, reason = "snapshot_read_failed", "生成任务领取检查失败");
            })?;
        let state = snapshot
            .as_ref()
            .and_then(|row| row.workflow_runtime_state.as_ref());
        if let Err(reason) = self.check_dispatch(state) {
            tracing::warn!(task_id = %self.task_id, reason, "生成任务领取被拒绝");
            return Ok(false);
        }
        Ok(true)
    }
}

/// 单章和批量共用排队事务。创建合并初始快照，恢复仅替换通过版本检查的快照。
pub(crate) enum GenerationTaskWrite {
    Create,
    Resume {
        expected_status: String,
        expected_completed_at: Option<NaiveDateTime>,
    },
}

impl GenerationTaskWrite {
    pub(crate) async fn persist(
        self,
        db: &DatabaseConnection,
        task_id: &str,
        active: batch_generation_task::ActiveModel,
        mut runtime_state: Value,
    ) -> Result<QueuedGeneration, AdmissionError> {
        use batch_generation_task::Column;
        let txn = db.begin().await?;
        let queued = QueuedGeneration::new(task_id, &runtime_state);
        let mode = match self {
            Self::Create => {
                active.insert(&txn).await?;
                ChapterGenerationSnapshotWriteMode::MergeRuntimeState
            }
            Self::Resume {
                expected_status,
                expected_completed_at,
            } => {
                // 同一任务恢复后可能再次失败，旧命令不能重置新一轮的检查点。
                let update = batch_generation_task::Entity::update_many()
                    .set(active)
                    .filter(Column::Id.eq(task_id))
                    .filter(Column::Status.eq(expected_status))
                    .filter(match expected_completed_at {
                        Some(time) => Column::CompletedAt.eq(time),
                        None => Column::CompletedAt.is_null(),
                    })
                    .filter(Column::Status.is_in(ChapterTaskStatus::RESUMABLE))
                    .exec(&txn)
                    .await?;
                if update.rows_affected != 1 {
                    return Err("Batch generation task changed before resume".into());
                }
                // 已锁定任务。预检后若正文或恢复位置变化，回滚重置，保留库内的新检查点。
                let current = super::load_chapter_generation_snapshot(&txn, task_id).await?;
                let state = current
                    .as_ref()
                    .and_then(|row| row.workflow_runtime_state.as_ref())
                    .unwrap_or(&Value::Null);
                // 单章领取后由 resume_committed 写入具体的失败诊断。
                if !queued.matches_position(state)
                    || state[single_commit::KEY] != runtime_state[single_commit::KEY]
                {
                    return Err("Batch generation checkpoint changed before resume".into());
                }
                ChapterGenerationSnapshotWriteMode::ReplaceRuntimeState
            }
        };
        batch_capacity::check(&txn, task_id).await?;
        runtime_state
            .as_object_mut()
            .ok_or("Invalid generation queue snapshot")?
            .insert(QueuedGeneration::KEY.into(), json!(queued.dispatch_id));
        persist_chapter_generation_runtime_snapshot(
            &txn,
            task_id,
            runtime_state,
            mode,
            Utc::now().naive_utc(),
        )
        .await?;
        txn.commit().await?;
        Ok(queued)
    }
}
