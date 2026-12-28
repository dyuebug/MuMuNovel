use sea_orm::{
    ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QuerySelect, Set, TransactionTrait,
};
use serde_json::{json, Value};

use crate::models::{batch_generation_task, chapter};
use crate::services::chapters::batch_generation::task_payload_base::{
    BatchGenerationFailedTerminalKind, BatchGenerationFailedTerminalSemantics,
};
use crate::services::chapters::generation::GenerationAttempt;

use super::chapter_commit::ChapterAttempt;
use super::{
    build_batch_generation_runtime_checkpoint_for_stage,
    build_retry_quality_runtime_patch_contract_from_workflow_state,
    persist_batch_generation_runtime_plan, upsert_batch_generation_runtime_snapshot,
    BatchGenerationAttemptProgression, BatchGenerationFailedChapterContext,
    BatchGenerationFailureKind, BatchGenerationRuntimeDriverProgression,
    BatchGenerationRuntimePersistencePlan, BatchGenerationSnapshotStage,
    BatchGenerationStepProgress,
};

pub(crate) fn build_batch_generation_retry_routing_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_runtime_state_service::retry_failure_quality_gate_routing",
        "scope": "retry_persistence_generic_failure_quality_gate_retry_progression",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/retry_routing_owner.rs",
            "backend-rs/src/api/system/health.rs"
        ],
        "behavior_contract": {
            "retry_persistence_entrypoints": [
                "BatchGenerationRetryPersistencePlan::new",
                "BatchGenerationRetryPersistencePlan::from_step_context",
                "BatchGenerationRetryPersistencePlan::build_waiting_snapshot",
                "BatchGenerationRetryPersistencePlan::persist"
            ],
            "routing_entrypoints": [
                "BatchGenerationGenericFailureRoutingPlan::from_step_error",
                "BatchGenerationGenericFailureRoutingPlan::from_step_context",
                "BatchGenerationGenericFailureRoutingPlan::persist_and_resolve",
                "BatchGenerationQualityGateRoutingPlan::from_terminal_semantics",
                "BatchGenerationQualityGateRoutingPlan::persist_and_resolve"
            ],
            "progression_entrypoints": [
                "BatchGenerationRetryProgressionPlan::new",
                "BatchGenerationRetryProgressionPlan::execute"
            ],
            "retry_policy_helpers": [
                "should_retry_batch_generation_attempt",
                "batch_generation_retry_backoff_seconds",
                "build_batch_generation_failed_task_error_message"
            ],
            "routing_contract": {
                "generic_failure_retry_contract": "retry while next_retry_count <= max_retries, otherwise persist failed terminal snapshot",
                "quality_gate_retry_contract": "retry only when terminal_semantics.kind=Retry and retry budget remains",
                "quality_gate_manual_review_contract": "manual review writes blocked runtime patch and stops driver progression",
                "retry_progression_contract": "retry path sleeps with bounded backoff and resumes same runtime driver"
            },
            "runtime_state_patch_dependencies": [
                "build_quality_gate_blocked_runtime_state_patch_from_workflow_state",
                "build_retry_quality_runtime_patch_contract_from_workflow_state"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_runtime_state_service",
            "chapter_batch_generation_active_gateway_smoke_service"
        ],
        "terminal_runtime_patch_owner_contract": crate::services::chapters::batch_generation::runtime_state::build_generation_terminal_runtime_patch_owner_contract(),
        "snapshot_persistence_owner_contract": crate::services::chapters::generation::runtime::snapshot_persistence_owner::build_chapter_generation_snapshot_owner_contract(),
        "validation_boundary": [
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test api::system::health",
            "python backend/tools/run_strangler_gateway_smoke.py --validate-manifest-only",
            "cargo check"
        ],
        "rollback_boundary": {
            "source_map_policy": "batch_generation_retry_routing_owner_is_rust_only_and_surviving_retry_quality_gate_surfaces_are_tracked_by_external_runtime_contracts",
            "runtime_state_keys": [
                "current_retry_count",
                "max_retries",
                "last_event",
                "last_message",
                "last_error",
                "retry_backoff_seconds",
                "quality_gate_decision",
                "quality_gate_label",
                "active_story_repair_payload"
            ],
            "delete_or_freeze_requires": "same_round_rollback_policy_and_active_retry_gateway_smoke"
        }
    })
}

pub(crate) fn should_retry_batch_generation_attempt(
    next_retry_count: i32,
    max_retries: i32,
) -> bool {
    next_retry_count >= 0 && next_retry_count <= max_retries.max(0)
}

fn next_retry_within_budget(current: i32, max_retries: i32) -> Option<i32> {
    current
        .checked_add(1)
        .filter(|&next| should_retry_batch_generation_attempt(next, max_retries))
}

pub(crate) fn batch_generation_retry_backoff_seconds(next_retry_count: i32) -> u64 {
    let exponent = next_retry_count.clamp(0, 4) as u32;
    2_u64.pow(exponent).min(10)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationRetryPersistenceContract {
    Generic,
    QualityGate {
        terminal_semantics: BatchGenerationFailedTerminalSemantics,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationRetryPersistencePlan {
    pub(crate) current_chapter_id: String,
    pub(crate) current_chapter_number: Option<i32>,
    pub(crate) completed_chapters: i32,
    pub(crate) total_chapters: i32,
    pub(crate) next_retry_count: i32,
    pub(crate) max_retries: i32,
    pub(crate) wait_seconds: u64,
    pub(crate) error_message: String,
    pub(crate) retry_contract: BatchGenerationRetryPersistenceContract,
}

pub(super) enum RetryCause<'a> {
    Generation(Option<&'a str>),
    Quality(Value),
}

impl BatchGenerationRetryPersistencePlan {
    pub(crate) fn new(
        chapter_model: &chapter::Model,
        progress: &BatchGenerationStepProgress,
        next_retry_count: i32,
        max_retries: i32,
        error_message: &str,
        retry_contract: BatchGenerationRetryPersistenceContract,
    ) -> Self {
        Self::from_step_context(
            &chapter_model.id,
            Some(chapter_model.chapter_number),
            progress,
            next_retry_count,
            max_retries,
            error_message,
            retry_contract,
        )
    }

    pub(crate) fn from_step_context(
        chapter_id: &str,
        chapter_number: Option<i32>,
        progress: &BatchGenerationStepProgress,
        next_retry_count: i32,
        max_retries: i32,
        error_message: &str,
        retry_contract: BatchGenerationRetryPersistenceContract,
    ) -> Self {
        Self {
            current_chapter_id: chapter_id.to_string(),
            current_chapter_number: chapter_number,
            completed_chapters: progress.completed,
            total_chapters: progress.total_chapters,
            next_retry_count: next_retry_count.max(0),
            max_retries,
            wait_seconds: batch_generation_retry_backoff_seconds(next_retry_count),
            error_message: error_message.to_string(),
            retry_contract,
        }
    }

    pub(crate) fn build_waiting_snapshot(&self) -> Value {
        let mut checkpoint = build_batch_generation_runtime_checkpoint_for_stage(
            BatchGenerationSnapshotStage::ChapterStarted,
            Some(&self.current_chapter_id),
            self.current_chapter_number,
            self.completed_chapters,
            self.total_chapters,
        );
        if let Some(checkpoint_object) = checkpoint.as_object_mut() {
            checkpoint_object.insert(
                "last_event".to_string(),
                Value::String("chapter_retry".to_string()),
            );
            checkpoint_object.insert(
                "last_message".to_string(),
                Value::String(match self.current_chapter_number {
                    Some(chapter_number) => format!(
                        "第 {} 章生成失败，{} 秒后进行第 {} 次重试",
                        chapter_number, self.wait_seconds, self.next_retry_count
                    ),
                    None => format!(
                        "章节生成失败，{} 秒后进行第 {} 次重试",
                        self.wait_seconds, self.next_retry_count
                    ),
                }),
            );
            checkpoint_object.insert(
                "current_retry_count".to_string(),
                Value::Number(self.next_retry_count.into()),
            );
            checkpoint_object.insert(
                "max_retries".to_string(),
                Value::Number(self.max_retries.into()),
            );
            checkpoint_object.insert(
                "retry_backoff_seconds".to_string(),
                Value::Number((self.wait_seconds as i64).into()),
            );
            checkpoint_object.insert(
                "last_error".to_string(),
                Value::String(self.error_message.clone()),
            );
            if let BatchGenerationRetryPersistenceContract::QualityGate { terminal_semantics } =
                &self.retry_contract
            {
                checkpoint_object.insert(
                    "terminal_reason".to_string(),
                    json!(terminal_semantics.reason),
                );
                checkpoint_object.insert(
                    "terminal_label".to_string(),
                    json!(terminal_semantics.label.clone()),
                );
                checkpoint_object.insert(
                    "review_required".to_string(),
                    json!(terminal_semantics.review_required),
                );
                checkpoint_object.insert(
                    "can_resume".to_string(),
                    json!(terminal_semantics.can_resume),
                );
                if terminal_semantics.kind == BatchGenerationFailedTerminalKind::Retry {
                    checkpoint_object
                        .insert("quality_gate_decision".to_string(), json!("auto_repair"));
                    checkpoint_object.insert(
                        "quality_gate_label".to_string(),
                        json!(terminal_semantics.label.clone()),
                    );
                    checkpoint_object.insert("phase".to_string(), json!("repair_pending"));
                }
            }
        }
        checkpoint
    }

    pub(crate) fn apply_to_active_model(&self, active: &mut batch_generation_task::ActiveModel) {
        active.status = Set("running".to_string());
        active.error_message = Set(None);
        active.current_chapter_id = Set(Some(self.current_chapter_id.clone()));
        active.current_chapter_number = Set(self.current_chapter_number);
        active.current_retry_count = Set(self.next_retry_count);
    }

    pub(super) async fn persist(
        &self,
        db: &DatabaseConnection,
        task_id: &str,
        cause: RetryCause<'_>,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let task = batch_generation_task::Entity::find_by_id(task_id)
            .lock_exclusive()
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(super::chapter_commit::STALE)?;
        if task.status != "running"
            || !super::chapter_commit::matches_run(task.started_at)
            || task.completed_chapters != self.completed_chapters
            || task.current_retry_count != self.next_retry_count.saturating_sub(1)
        {
            return Err(super::chapter_commit::STALE.into());
        }
        let snapshot = super::load_chapter_generation_snapshot(&txn, task_id).await?;
        match &cause {
            RetryCause::Generation(expected) => super::chapter_commit::verify_generation_failure(
                &task,
                *expected,
                snapshot.as_ref(),
            )?,
            RetryCause::Quality(_) => {
                super::chapter_commit::verify_before_clear(
                    &txn,
                    &task,
                    Some(&self.current_chapter_id),
                    snapshot.as_ref(),
                )
                .await?
            }
        }
        let mut active = batch_generation_task::ActiveModel::default();
        self.apply_to_active_model(&mut active);
        // 退避期间可能被取消，也可能已有另一个尝试推进了计数。
        let mut update = batch_generation_task::Entity::update_many()
            .set(active)
            .filter(batch_generation_task::Column::Id.eq(task_id))
            .filter(batch_generation_task::Column::Status.eq("running"))
            .filter(batch_generation_task::Column::CompletedChapters.eq(self.completed_chapters))
            .filter(
                batch_generation_task::Column::CurrentRetryCount
                    .eq(self.next_retry_count.saturating_sub(1)),
            );
        if let Some(started) = super::chapter_commit::run_timestamp() {
            update = update.filter(batch_generation_task::Column::StartedAt.eq(started));
        }
        let update = update.exec(&txn).await.map_err(|e| e.to_string())?;
        if update.rows_affected != 1 {
            return Err("Batch generation retry rejected by task progress".into());
        }
        let mut waiting = self.build_waiting_snapshot();
        if let RetryCause::Quality(patch) = cause {
            waiting = super::merge_batch_generation_runtime_state(Some(waiting), patch);
            // 只有质量门明确要求重新生成时，才允许下一次尝试替换已保存的正文。
            waiting[super::chapter_commit::KEY] = Value::Null;
        }
        upsert_batch_generation_runtime_snapshot(&txn, task_id, waiting).await?;
        txn.commit().await.map_err(|e| e.to_string())
    }

    async fn persist_and_wait(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        cause: RetryCause<'_>,
    ) -> BatchGenerationAttemptProgression {
        let task_id = attempt.task_id;
        if let Err(error) = self.persist(db, task_id, cause).await {
            if error == super::chapter_commit::CHANGED {
                let progress =
                    BatchGenerationStepProgress::new(self.completed_chapters, self.total_chapters);
                let failed = BatchGenerationStepFailureContext::new(
                    &self.current_chapter_id,
                    self.current_chapter_number,
                    None,
                    &progress,
                    self.next_retry_count.saturating_sub(1),
                    &error,
                )
                .failure_plan(BatchGenerationFailureKind::GenerationError);
                persist_batch_generation_runtime_plan(db, task_id, failed).await;
            }
            tracing::warn!("批量生成重试检查点未提交，停止推进");
            return BatchGenerationAttemptProgression::Driver(
                BatchGenerationRuntimeDriverProgression::Stop,
            );
        }
        BatchGenerationRetryProgressionPlan::new(self.next_retry_count)
            .execute(db, attempt)
            .await
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct BatchGenerationStepFailureContext<'a> {
    chapter_id: &'a str,
    chapter_number: Option<i32>,
    chapter_title: Option<&'a str>,
    progress: &'a BatchGenerationStepProgress,
    current_retry_count: i32,
    error_message: &'a str,
}

impl<'a> BatchGenerationStepFailureContext<'a> {
    pub(crate) fn new(
        chapter_id: &'a str,
        chapter_number: Option<i32>,
        chapter_title: Option<&'a str>,
        progress: &'a BatchGenerationStepProgress,
        current_retry_count: i32,
        error_message: &'a str,
    ) -> Self {
        Self {
            chapter_id,
            chapter_number,
            chapter_title,
            progress,
            current_retry_count,
            error_message,
        }
    }

    pub(super) fn failure_plan(
        self,
        kind: BatchGenerationFailureKind,
    ) -> BatchGenerationRuntimePersistencePlan {
        BatchGenerationRuntimePersistencePlan::failed(
            BatchGenerationFailedChapterContext::new(
                Some(self.chapter_id),
                self.chapter_number,
                self.chapter_title,
                self.progress.clone(),
                self.current_retry_count,
            ),
            kind,
            self.error_message.to_string(),
            build_batch_generation_failed_task_error_message(
                self.chapter_number,
                self.current_retry_count,
                self.error_message,
            ),
        )
    }

    pub(super) fn from_chapter(
        chapter_model: &'a chapter::Model,
        progress: &'a BatchGenerationStepProgress,
        current_retry_count: i32,
        error_message: &'a str,
    ) -> Self {
        Self::new(
            &chapter_model.id,
            Some(chapter_model.chapter_number),
            Some(&chapter_model.title),
            progress,
            current_retry_count,
            error_message,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationGenericFailureRoutingPlan {
    Retry(BatchGenerationRetryPersistencePlan),
    Stop(BatchGenerationRuntimePersistencePlan),
}

impl BatchGenerationGenericFailureRoutingPlan {
    pub(crate) fn from_step_error(
        chapter_model: &chapter::Model,
        progress: &BatchGenerationStepProgress,
        current_retry_count: i32,
        max_retries: i32,
        failure_kind: BatchGenerationFailureKind,
        error_message: &str,
    ) -> Self {
        Self::from_step_context(
            BatchGenerationStepFailureContext::from_chapter(
                chapter_model,
                progress,
                current_retry_count,
                error_message,
            ),
            max_retries,
            failure_kind,
        )
    }

    pub(crate) fn from_step_context(
        context: BatchGenerationStepFailureContext<'_>,
        max_retries: i32,
        failure_kind: BatchGenerationFailureKind,
    ) -> Self {
        if let Some(next_retry_count) =
            next_retry_within_budget(context.current_retry_count, max_retries)
        {
            return Self::Retry(BatchGenerationRetryPersistencePlan::from_step_context(
                context.chapter_id,
                context.chapter_number,
                context.progress,
                next_retry_count,
                max_retries,
                context.error_message,
                BatchGenerationRetryPersistenceContract::Generic,
            ));
        }

        Self::Stop(context.failure_plan(failure_kind))
    }

    pub(crate) async fn persist_and_resolve(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        expected_chapter_id: Option<&str>,
    ) -> BatchGenerationAttemptProgression {
        match self {
            Self::Retry(plan) => {
                plan.persist_and_wait(db, attempt, RetryCause::Generation(expected_chapter_id))
                    .await
            }
            Self::Stop(plan) => {
                if plan
                    .persist_generation_failure(db, attempt.task_id, expected_chapter_id)
                    .await
                    .is_err()
                {
                    tracing::warn!("批量生成失败检查点未提交，停止推进");
                }
                BatchGenerationAttemptProgression::Driver(
                    BatchGenerationRuntimeDriverProgression::Stop,
                )
            }
        }
    }
}

pub(crate) fn build_batch_generation_failed_task_error_message(
    chapter_number: Option<i32>,
    retry_count: i32,
    error_message: &str,
) -> String {
    match chapter_number {
        Some(chapter_number) => format!(
            "第{}章生成失败(重试{}次): {}",
            chapter_number,
            retry_count.max(0),
            error_message
        ),
        None => format!(
            "章节生成失败(重试{}次): {}",
            retry_count.max(0),
            error_message
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationQualityGateRoutingPlan {
    Retry {
        runtime_state_patch: Value,
        persistence_plan: BatchGenerationRetryPersistencePlan,
        next_retry_count: i32,
    },
}

impl BatchGenerationQualityGateRoutingPlan {
    pub(crate) fn from_terminal_semantics(
        chapter_model: &chapter::Model,
        progress: &BatchGenerationStepProgress,
        workflow_runtime_state: Option<&Value>,
        current_retry_count: i32,
        max_retries: i32,
        terminal_semantics: BatchGenerationFailedTerminalSemantics,
    ) -> Option<Self> {
        match terminal_semantics.kind {
            BatchGenerationFailedTerminalKind::ManualReview => None,
            BatchGenerationFailedTerminalKind::Retry => {
                let next_retry_count = next_retry_within_budget(current_retry_count, max_retries)?;

                let retry_label = terminal_semantics.label.clone();
                let retry_message = format!(
                    "第{}章触发质量修复重试: {}",
                    chapter_model.chapter_number, retry_label
                );
                Some(Self::Retry {
                    runtime_state_patch: Value::Object(
                        build_retry_quality_runtime_patch_contract_from_workflow_state(
                            workflow_runtime_state,
                            chapter_model.chapter_number,
                            &retry_label,
                        ),
                    ),
                    persistence_plan: BatchGenerationRetryPersistencePlan::new(
                        chapter_model,
                        progress,
                        next_retry_count,
                        max_retries,
                        &retry_message,
                        BatchGenerationRetryPersistenceContract::QualityGate { terminal_semantics },
                    ),
                    next_retry_count,
                })
            }
            BatchGenerationFailedTerminalKind::Error => None,
        }
    }

    pub(crate) async fn persist_and_resolve(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
    ) -> BatchGenerationAttemptProgression {
        match self {
            BatchGenerationQualityGateRoutingPlan::Retry {
                runtime_state_patch,
                persistence_plan,
                ..
            } => {
                persistence_plan
                    .persist_and_wait(db, attempt, RetryCause::Quality(runtime_state_patch))
                    .await
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BatchGenerationRetryProgressionPlan {
    next_retry_count: i32,
}

impl BatchGenerationRetryProgressionPlan {
    pub(crate) fn new(next_retry_count: i32) -> Self {
        Self { next_retry_count }
    }

    pub(crate) async fn execute(
        self,
        db: &DatabaseConnection,
        previous: &ChapterAttempt<'_>,
    ) -> BatchGenerationAttemptProgression {
        // 退避检查点已经推进生成重试计数，轮次、章节和完成数保持不变。
        let next = ChapterAttempt {
            retry: self.next_retry_count,
            ..*previous
        };
        let seconds = batch_generation_retry_backoff_seconds(next.retry);
        match GenerationAttempt::Batch(&next)
            .wait_for_backoff(db, seconds)
            .await
        {
            Ok(()) => BatchGenerationAttemptProgression::Retry(next.retry),
            Err(_) => BatchGenerationAttemptProgression::Driver(
                BatchGenerationRuntimeDriverProgression::Stop,
            ),
        }
    }
}
