use sea_orm::{DatabaseConnection, EntityTrait};
use serde_json::{json, Value};

use crate::models::{batch_generation_snapshot, batch_generation_task, chapter};
use crate::services::chapters::generation::runtime::story_repair_quality_context_owner::load_recent_batch_story_repair_quality_summary;
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::single_generation::prepare::check_chapter_generation_prerequisites;

use super::chapter_commit::{AnalysisAttemptKey, ChapterAttempt};
use super::follow_up_analysis_owner::{FollowUpAnalysisError, MAX_ANALYSIS_ATTEMPTS};
use super::{
    build_batch_generation_selected_candidate_event_snapshot, load_chapter_generation_snapshot,
    persist_batch_generation_runtime_plan,
    resolve_batch_generation_quality_gate_terminal_semantics,
    runtime_snapshot_owner::persist_running_snapshot, BatchGenerationAttemptInputPlan,
    BatchGenerationExecutionInput, BatchGenerationFailedChapterContext, BatchGenerationFailureKind,
    BatchGenerationFollowUpAnalysisPlan, BatchGenerationGenericFailureRoutingPlan,
    BatchGenerationPersistedRuntimeContext, BatchGenerationQualityGateRoutingPlan,
    BatchGenerationRuntimePersistencePlan, BatchGenerationRuntimeSession,
    BatchGenerationStepFailureContext,
};

pub(crate) fn build_batch_generation_runtime_driver_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_runtime_state_service::runtime_driver_execution_chain",
        "scope": "runtime_lifecycle_step_execution_post_write_guard_post_analysis_terminal_and_follow_up_loop",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/runtime_driver_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime.rs",
            "backend-rs/src/api/system/health.rs"
        ],
        "behavior_contract": {
            "runtime_lifecycle_entrypoints": [
                "BatchGenerationRuntimeLifecyclePlan::start",
                "BatchGenerationRuntimeLifecyclePlan::from_execution_input",
                "BatchGenerationRuntimeLifecyclePlan::execute"
            ],
            "step_execution_entrypoints": [
                "PreparedBatchGenerationStepExecution::start",
                "PreparedBatchGenerationStepExecution::prepare",
                "PreparedBatchGenerationStepExecution::execute"
            ],
            "post_write_and_terminal_entrypoints": [
                "BatchGenerationPostWriteGuardPlan::for_chapter",
                "BatchGenerationPostWriteGuardPlan::execute",
                "BatchGenerationPostAnalysisTerminalPlan::on_success",
                "BatchGenerationPostAnalysisTerminalPlan::on_failure",
                "BatchGenerationPostAnalysisTerminalPlan::execute"
            ],
            "follow_up_analysis_entrypoints": [
                "BatchGenerationFollowUpAnalysisPlan::from_generated_result",
                "BatchGenerationFollowUpAnalysisPlan::execute"
            ],
            "driver_outcome_contract": {
                "continue_owner": "BatchGenerationRuntimeDriverProgression::Continue",
                "stop_owner": "BatchGenerationRuntimeDriverProgression::Stop",
                "retry_owner": "BatchGenerationAttemptProgression::Retry",
                "task_cancelled_contract": "cancel command persists terminal state before signalling the driver to stop",
                "quality_gate_contract": "post-analysis terminal routes retries within budget and treats manual review as telemetry"
            },
            "runtime_dependencies": [
                "check_chapter_generation_prerequisites",
                "BatchGenerationAttemptInputPlan::execute",
                "build_batch_generation_selected_candidate_event_snapshot",
                "load_recent_batch_story_repair_quality_summary",
                "post_write_guard_requires_non_empty_chapter_content"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_runtime_state_service",
            "chapter_batch_generation_active_gateway_smoke_service"
        ],
        "selected_candidate_event_owner_contract": crate::services::chapters::batch_generation::runtime_state::build_batch_generation_selected_candidate_event_owner_contract(),
        "follow_up_analysis_owner_contract": crate::services::chapters::batch_generation::runtime_state::build_batch_generation_follow_up_analysis_owner_contract(),
        "story_repair_quality_context_owner_contract": crate::services::chapters::generation::runtime::story_repair_quality_context_owner::build_story_repair_quality_context_owner_contract(),
        "snapshot_persistence_owner_contract": crate::services::chapters::generation::runtime::snapshot_persistence_owner::build_chapter_generation_snapshot_owner_contract(),
        "validation_boundary": [
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test api::system::health",
            "cargo check"
        ],
        "rollback_boundary": {
            "source_map_policy": "batch_generation_runtime_driver_owner_is_rust_only_and_surviving_driver_orchestration_surfaces_are_tracked_by_external_runtime_contracts",
            "runtime_state_keys": [
                "phase",
                "progress",
                "status",
                "last_event",
                "last_message",
                "selected_candidate_events",
                "analysis_task_message",
                "analysis_last_error",
                "active_story_repair_payload"
            ],
            "delete_or_freeze_requires": "same_round_rollback_policy_and_active_runtime_driver_smoke"
        }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationStepProgress {
    pub(crate) completed: i32,
    pub(crate) total_chapters: i32,
}

impl BatchGenerationStepProgress {
    pub(crate) fn new(completed: i32, total_chapters: i32) -> Self {
        Self {
            completed,
            total_chapters,
        }
    }

    pub(crate) fn advance(&self) -> Self {
        Self {
            completed: self.completed + 1,
            total_chapters: self.total_chapters,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PreparedBatchGenerationStepExecution {
    pub(crate) chapter_model: chapter::Model,
    pub(crate) retry_count: i32,
    pub(crate) max_retries: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationRuntimeDriverProgression {
    Continue(BatchGenerationStepProgress),
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationAttemptProgression {
    Retry(i32),
    Driver(BatchGenerationRuntimeDriverProgression),
}

impl PreparedBatchGenerationStepExecution {
    pub(crate) async fn start(
        db: &DatabaseConnection,
        queued: &super::QueuedGeneration,
        session: &BatchGenerationRuntimeSession,
        chapter_id: &str,
        progress: &BatchGenerationStepProgress,
    ) -> BatchGenerationRuntimeDriverProgression {
        let task_id = &queued.task_id;
        let mut expected_retry = None;
        loop {
            match Self::prepare(db, task_id, chapter_id, progress, expected_retry).await {
                Ok(step) => return step.execute(db, queued, session, progress).await,
                Err(BatchGenerationAttemptProgression::Retry(next)) => expected_retry = Some(next),
                Err(BatchGenerationAttemptProgression::Driver(outcome)) => return outcome,
            }
        }
    }

    async fn prepare(
        db: &DatabaseConnection,
        task_id: &str,
        chapter_id: &str,
        progress: &BatchGenerationStepProgress,
        expected_retry: Option<i32>,
    ) -> Result<Self, BatchGenerationAttemptProgression> {
        let Some(task) = running_task(db, task_id, expected_retry).await else {
            return Err(BatchGenerationAttemptProgression::Driver(
                BatchGenerationRuntimeDriverProgression::Stop,
            ));
        };
        let (kind, message) = match chapter::Entity::find_by_id(chapter_id).one(db).await {
            Ok(Some(chapter_model)) if chapter_model.project_id == task.project_id => {
                return Ok(Self {
                    chapter_model,
                    retry_count: task.current_retry_count.max(0),
                    max_retries: task.max_retries.max(0),
                });
            }
            Ok(Some(_)) => (
                BatchGenerationFailureKind::GenerationError,
                format!("章节 {chapter_id} 项目不匹配"),
            ),
            Ok(None) => (
                BatchGenerationFailureKind::MissingChapter,
                format!("章节 {chapter_id} 不存在"),
            ),
            Err(error) => (
                BatchGenerationFailureKind::LoadChapterError,
                format!("加载章节失败: {error}"),
            ),
        };

        let failure = BatchGenerationStepFailureContext::new(
            chapter_id,
            None,
            None,
            progress,
            task.current_retry_count,
            &message,
        );
        Err(BatchGenerationGenericFailureRoutingPlan::from_step_context(
            failure,
            task.max_retries.max(0),
            kind,
        )
        .persist_and_resolve(
            db,
            &ChapterAttempt::from_task(&task, chapter_id),
            task.current_chapter_id.as_deref(),
        )
        .await)
    }

    async fn execute(
        mut self,
        db: &DatabaseConnection,
        queued: &super::QueuedGeneration,
        session: &BatchGenerationRuntimeSession,
        progress: &BatchGenerationStepProgress,
    ) -> BatchGenerationRuntimeDriverProgression {
        let task_id = queued.task_id.as_str();
        let mut expected_commit = (progress.completed == 0 && !queued.batch_commit.is_null())
            .then_some(&queued.batch_commit);
        loop {
            if BatchGenerationRuntimePersistencePlan::chapter_started(
                &self.chapter_model,
                progress.completed,
                progress.total_chapters,
                self.retry_count,
            )
            .persist(db, task_id)
            .await
            .is_err()
            {
                tracing::warn!(task_id, "批量生成检查点未提交，停止推进");
                return BatchGenerationRuntimeDriverProgression::Stop;
            }

            let attempt = ChapterAttempt {
                task_id,
                user_id: &session.user_id,
                chapter_id: &self.chapter_model.id,
                started_at: super::chapter_commit::run_timestamp(),
                completed: progress.completed,
                retry: self.retry_count,
                analysis: None,
            };
            let progression = match self
                .execute_attempt(db, &attempt, session, progress, expected_commit)
                .await
            {
                // 仅质量门重试会在事务内清除正文凭据。普通错误重试仍须恢复原结果。
                Ok(BatchGenerationAttemptProgression::Retry(next)) => {
                    expected_commit = None;
                    BatchGenerationAttemptProgression::Retry(next)
                }
                Ok(progression) => progression,
                Err(error) => {
                    BatchGenerationGenericFailureRoutingPlan::from_step_error(
                        &self.chapter_model,
                        progress,
                        self.retry_count,
                        self.max_retries,
                        BatchGenerationFailureKind::GenerationError,
                        &error,
                    )
                    .persist_and_resolve(db, &attempt, Some(attempt.chapter_id))
                    .await
                }
            };
            match progression {
                BatchGenerationAttemptProgression::Retry(next) => self.retry_count = next,
                BatchGenerationAttemptProgression::Driver(outcome) => return outcome,
            }
        }
    }

    // 只有普通生成错误交给外层重试。执行权、正文冲突和分析失败各自保留原有终止语义。
    async fn execute_attempt(
        &self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        session: &BatchGenerationRuntimeSession,
        progress: &BatchGenerationStepProgress,
        expected_commit: Option<&Value>,
    ) -> Result<BatchGenerationAttemptProgression, String> {
        use BatchGenerationAttemptProgression::Driver;
        use BatchGenerationRuntimeDriverProgression::Stop;
        let chapter = &self.chapter_model;
        let task_id = attempt.task_id;
        let prerequisite = check_chapter_generation_prerequisites(db, chapter).await?;
        if !prerequisite.can_generate {
            return Err(format!("章节生成失败: {}", prerequisite.error_message));
        }

        let generated = match BatchGenerationAttemptInputPlan::execute(
            db,
            attempt,
            session,
            chapter,
            expected_commit,
        )
        .await
        {
            Ok(result) => result,
            Err(error) if error == super::chapter_commit::CHANGED => {
                return Ok(Driver(
                    fail_changed_chapter(db, task_id, chapter, progress, attempt.retry).await,
                ));
            }
            Err(error) if error == super::chapter_commit::STALE => {
                tracing::warn!(task_id, "批量章节写入已过期或内容已变更，停止执行");
                return Ok(Driver(Stop));
            }
            Err(error) => return Err(error),
        };
        if let Some(snapshot) = build_batch_generation_selected_candidate_event_snapshot(
            &generated,
            session.total_chapters == 1,
        ) {
            let _ = persist_running_snapshot(db, attempt, snapshot).await;
        }

        if let Some(outcome) = resolve_non_applied_generated_result_quality_gate_outcome(
            db,
            task_id,
            attempt.retry,
            chapter,
            progress,
            &generated,
        )
        .await
        {
            return Ok(outcome);
        }
        if BatchGenerationPostWriteGuardPlan::for_chapter(&chapter.id)
            .execute(db, task_id)
            .await?
            == BatchGenerationPostWriteGuardOutcome::Stop
        {
            return Ok(Driver(Stop));
        }

        let analysis = BatchGenerationFollowUpAnalysisPlan::from_generated_result(&generated)
            .execute(db, attempt, session)
            .await;
        let terminal = match analysis {
            Ok(state) => {
                BatchGenerationPostAnalysisTerminalPlan::on_success(chapter, progress, state)
            }
            Err(FollowUpAnalysisError::Changed) => {
                return Ok(Driver(
                    fail_changed_chapter(db, task_id, chapter, progress, attempt.retry).await,
                ));
            }
            Err(FollowUpAnalysisError::Checkpoint) => {
                tracing::warn!(task_id, "分析检查点未提交，停止推进");
                return Ok(Driver(Stop));
            }
            Err(FollowUpAnalysisError::Analysis { message, key }) => {
                BatchGenerationPostAnalysisTerminalPlan::on_failure(chapter, progress, message, key)
            }
        };
        Ok(terminal.execute(db, task_id, attempt.retry).await)
    }

    #[cfg(test)]
    pub(crate) fn from_task_and_chapter(
        task_model: &batch_generation_task::Model,
        chapter_model: &chapter::Model,
    ) -> Self {
        Self {
            chapter_model: chapter_model.clone(),
            retry_count: task_model.current_retry_count.max(0),
            max_retries: task_model.max_retries.max(0),
        }
    }
}

pub(crate) fn build_non_applied_generated_result_quality_runtime_state(
    generated_result: &GeneratedChapterResult,
) -> Value {
    let mut state = serde_json::Map::new();

    if let Some(quality_metrics) = generated_result.quality_metrics.clone() {
        state.insert(
            "latest_quality_metrics".to_string(),
            quality_metrics.clone(),
        );
        state.insert("quality_metrics_summary".to_string(), quality_metrics);
    }

    let active_story_repair_payload = generated_result
        .candidate_draft
        .as_ref()
        .and_then(|draft| draft.get("repair_payload"))
        .filter(|payload| payload.is_object())
        .filter(|payload| {
            payload
                .get("quality_gate_decision")
                .and_then(Value::as_str)
                .map(str::trim)
                .is_some_and(|decision| decision != "manual_review")
        })
        .cloned()
        .or_else(|| {
            let action = generated_result.quality_gate_action.as_deref()?.trim();
            if action.is_empty() || action == "continue" || action == "manual_review" {
                return None;
            }

            let (decision, phase, fallback_label) = match action {
                "retry" | "repair" | "auto_repair" => {
                    ("auto_repair", "repair_pending", "建议继续修复")
                }
                _ => (action, "quality_blocked", "质量门禁未通过"),
            };

            Some(json!({
                "quality_gate_decision": decision,
                "quality_gate_label": generated_result
                    .quality_gate_message
                    .as_deref()
                    .filter(|message| !message.trim().is_empty())
                    .unwrap_or(fallback_label),
                "phase": phase,
            }))
        });

    if let Some(active_story_repair_payload) = active_story_repair_payload {
        state.insert(
            "active_story_repair_payload".to_string(),
            active_story_repair_payload,
        );
    }

    Value::Object(state)
}

pub(super) async fn resolve_non_applied_generated_result_quality_gate_outcome(
    db: &DatabaseConnection,
    task_id: &str,
    retry_count: i32,
    chapter_model: &chapter::Model,
    progress: &BatchGenerationStepProgress,
    generated_result: &GeneratedChapterResult,
) -> Option<BatchGenerationAttemptProgression> {
    if generated_result.content_applied {
        return None;
    }

    let Some(task) = running_task(db, task_id, Some(retry_count)).await else {
        return Some(BatchGenerationAttemptProgression::Driver(
            BatchGenerationRuntimeDriverProgression::Stop,
        ));
    };
    let state = build_non_applied_generated_result_quality_runtime_state(generated_result);
    let plan = quality_retry_plan(chapter_model, progress, &task, None, Some(&state))?;
    Some(
        plan.persist_and_resolve(db, &ChapterAttempt::from_task(&task, &chapter_model.id))
            .await,
    )
}

// 缺少执行权或读取失败时停止，不能把未知预算解释成重试已耗尽。
async fn running_task(
    db: &DatabaseConnection,
    task_id: &str,
    expected_retry_count: Option<i32>,
) -> Option<batch_generation_task::Model> {
    match batch_generation_task::Entity::find_by_id(task_id)
        .one(db)
        .await
    {
        Ok(Some(task))
            if task.status == "running"
                && super::chapter_commit::matches_run(task.started_at)
                && expected_retry_count.is_none_or(|count| count == task.current_retry_count) =>
        {
            Some(task)
        }
        Ok(_) => None,
        Err(_) => {
            tracing::warn!(task_id, "读取批量任务执行状态失败，停止推进");
            None
        }
    }
}

async fn fail_changed_chapter(
    db: &DatabaseConnection,
    task_id: &str,
    chapter: &chapter::Model,
    progress: &BatchGenerationStepProgress,
    retry_count: i32,
) -> BatchGenerationRuntimeDriverProgression {
    let failed = BatchGenerationStepFailureContext::from_chapter(
        chapter,
        progress,
        retry_count,
        super::chapter_commit::CHANGED,
    )
    .failure_plan(BatchGenerationFailureKind::GenerationError);
    persist_batch_generation_runtime_plan(db, task_id, failed).await;
    BatchGenerationRuntimeDriverProgression::Stop
}

fn quality_retry_plan(
    chapter: &chapter::Model,
    progress: &BatchGenerationStepProgress,
    task: &batch_generation_task::Model,
    snapshot: Option<&batch_generation_snapshot::Model>,
    current_state: Option<&Value>,
) -> Option<BatchGenerationQualityGateRoutingPlan> {
    let state = current_state.or_else(|| snapshot?.workflow_runtime_state.as_ref());
    let count = task.current_retry_count.max(0);
    let max = task.max_retries.max(0);
    let semantics =
        resolve_batch_generation_quality_gate_terminal_semantics(snapshot, state, count, max)?;
    BatchGenerationQualityGateRoutingPlan::from_terminal_semantics(
        chapter, progress, state, count, max, semantics,
    )
}

pub(crate) struct BatchGenerationRuntimeLifecyclePlan {
    pub(crate) session: BatchGenerationRuntimeSession,
    pub(crate) chapter_ids: Vec<String>,
}

impl BatchGenerationRuntimeLifecyclePlan {
    pub(crate) async fn start(
        db: &DatabaseConnection,
        queued: &super::QueuedGeneration,
        execution_input: BatchGenerationExecutionInput,
    ) {
        Self::from_execution_input(execution_input)
            .execute(db, queued)
            .await;
    }

    pub(crate) fn from_execution_input(execution_input: BatchGenerationExecutionInput) -> Self {
        let (session, chapter_ids) =
            BatchGenerationRuntimeSession::from_execution_input(execution_input);

        Self {
            session,
            chapter_ids,
        }
    }

    async fn execute(self, db: &DatabaseConnection, queued: &super::QueuedGeneration) {
        // 统一到数据库可精确往返的微秒精度，避免旧执行者在恢复后写回。
        let now = chrono::Utc::now();
        let start = chrono::DateTime::from_timestamp_micros(now.timestamp_micros())
            .unwrap_or(now)
            .naive_utc();
        super::chapter_commit::RUN_STARTED_AT
            .scope(start, self.execute_run(db, queued))
            .await;
    }

    async fn execute_run(self, db: &DatabaseConnection, queued: &super::QueuedGeneration) {
        let task_id = queued.task_id.as_str();
        let Ok(registration) = BatchGenerationRuntimePersistencePlan::claim(
            db,
            queued,
            &self.session.user_id,
            self.session.total_chapters,
        )
        .await
        else {
            tracing::warn!(task_id, "批量生成任务未领取，停止推进");
            return;
        };
        let token = registration.token();
        tokio::select! {
            biased;
            _ = token.cancelled() => {}
            _ = self.run_chapters(db, queued) => {}
        }
    }

    async fn run_chapters(self, db: &DatabaseConnection, queued: &super::QueuedGeneration) {
        let mut progress = BatchGenerationStepProgress::new(0, self.session.total_chapters);

        for chapter_id in &self.chapter_ids {
            match PreparedBatchGenerationStepExecution::start(
                db,
                queued,
                &self.session,
                chapter_id,
                &progress,
            )
            .await
            {
                BatchGenerationRuntimeDriverProgression::Continue(next_progress) => {
                    progress = next_progress;
                }
                BatchGenerationRuntimeDriverProgression::Stop => {
                    return;
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationPostWriteGuardPlan {
    pub(crate) chapter_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BatchGenerationPostWriteGuardOutcome {
    Continue,
    Stop,
}

impl BatchGenerationPostWriteGuardPlan {
    pub(crate) fn for_chapter(chapter_id: &str) -> Self {
        Self {
            chapter_id: chapter_id.to_string(),
        }
    }

    pub(crate) async fn execute(
        self,
        db: &DatabaseConnection,
        task_id: &str,
    ) -> Result<BatchGenerationPostWriteGuardOutcome, String> {
        let task_running = batch_generation_task::Entity::find_by_id(task_id)
            .one(db)
            .await
            .map_err(|error| error.to_string())?
            .is_some_and(|task| {
                task.status == "running" && super::chapter_commit::matches_run(task.started_at)
            });
        if !task_running {
            return Ok(Self::resolve(false, true));
        }

        let Some(chapter_model) = chapter::Entity::find_by_id(&self.chapter_id)
            .one(db)
            .await
            .map_err(|error| error.to_string())?
        else {
            return Ok(Self::resolve(true, false));
        };

        let chapter_content_written = chapter_model
            .content
            .as_ref()
            .map(|content| !content.trim().is_empty())
            .unwrap_or(false);
        if !chapter_content_written {
            return Err("章节生成完成后正文未写入".to_string());
        }

        Ok(Self::resolve(true, true))
    }

    pub(crate) fn resolve(
        task_exists: bool,
        chapter_content_written: bool,
    ) -> BatchGenerationPostWriteGuardOutcome {
        if task_exists && chapter_content_written {
            BatchGenerationPostWriteGuardOutcome::Continue
        } else {
            BatchGenerationPostWriteGuardOutcome::Stop
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BatchGenerationPostAnalysisTerminalOutcome {
    Success {
        current_quality_runtime_state: Option<Value>,
    },
    Failure {
        analysis_error: String,
        key: AnalysisAttemptKey,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BatchGenerationPostAnalysisTerminalPlan {
    pub(crate) chapter_model: chapter::Model,
    pub(crate) progress: BatchGenerationStepProgress,
    pub(crate) outcome: BatchGenerationPostAnalysisTerminalOutcome,
}

impl BatchGenerationPostAnalysisTerminalPlan {
    pub(crate) fn on_success(
        chapter_model: &chapter::Model,
        progress: &BatchGenerationStepProgress,
        current_quality_runtime_state: Option<Value>,
    ) -> Self {
        Self {
            chapter_model: chapter_model.clone(),
            progress: progress.clone(),
            outcome: BatchGenerationPostAnalysisTerminalOutcome::Success {
                current_quality_runtime_state,
            },
        }
    }

    pub(crate) fn on_failure(
        chapter_model: &chapter::Model,
        progress: &BatchGenerationStepProgress,
        analysis_error: String,
        key: AnalysisAttemptKey,
    ) -> Self {
        Self {
            chapter_model: chapter_model.clone(),
            progress: progress.clone(),
            outcome: BatchGenerationPostAnalysisTerminalOutcome::Failure {
                analysis_error,
                key,
            },
        }
    }

    pub(crate) async fn execute(
        self,
        db: &DatabaseConnection,
        task_id: &str,
        retry_count: i32,
    ) -> BatchGenerationAttemptProgression {
        let current_state = match &self.outcome {
            BatchGenerationPostAnalysisTerminalOutcome::Success {
                current_quality_runtime_state,
            } => current_quality_runtime_state.as_ref(),
            BatchGenerationPostAnalysisTerminalOutcome::Failure {
                analysis_error,
                key,
            } => {
                return self
                    .fail_after_analysis(db, task_id, retry_count, analysis_error, key)
                    .await;
            }
        };
        let stop = BatchGenerationAttemptProgression::Driver(
            BatchGenerationRuntimeDriverProgression::Stop,
        );
        let Some(task) = running_task(db, task_id, Some(retry_count)).await else {
            return stop;
        };
        let Ok(snapshot) = load_chapter_generation_snapshot(db, task_id).await else {
            tracing::warn!(task_id, "读取批量质量检查点失败，停止推进");
            return stop;
        };
        if let Some(plan) = quality_retry_plan(
            &self.chapter_model,
            &self.progress,
            &task,
            snapshot.as_ref(),
            current_state,
        ) {
            return plan
                .persist_and_resolve(
                    db,
                    &ChapterAttempt::from_task(&task, &self.chapter_model.id),
                )
                .await;
        }

        let context = BatchGenerationPersistedRuntimeContext::from_snapshot(snapshot);
        let next = self.progress.advance();
        let mut success = BatchGenerationRuntimePersistencePlan::chapter_succeeded(
            &self.chapter_model,
            next.completed,
            next.total_chapters,
            retry_count,
        );
        success.runtime_patch = self.story_repair_patch(db, task_id, context).await;
        match success.persist(db, task_id).await {
            Ok(()) => BatchGenerationAttemptProgression::Driver(
                BatchGenerationRuntimeDriverProgression::Continue(next),
            ),
            Err(error) if error == super::chapter_commit::CHANGED => {
                BatchGenerationAttemptProgression::Driver(
                    fail_changed_chapter(
                        db,
                        task_id,
                        &self.chapter_model,
                        &self.progress,
                        task.current_retry_count,
                    )
                    .await,
                )
            }
            Err(_) => {
                tracing::warn!(task_id, "章节成功检查点未提交，停止推进");
                stop
            }
        }
    }

    async fn fail_after_analysis(
        &self,
        db: &DatabaseConnection,
        task_id: &str,
        retry_count: i32,
        analysis_error: &str,
        key: &AnalysisAttemptKey,
    ) -> BatchGenerationAttemptProgression {
        let analysis_retry = key.retry_count;
        let reason = format!("分析失败，已重试{analysis_retry}次: {analysis_error}");
        // 任务与章节失败条目使用生成计数，分析次数只进入分析诊断。
        let mut failure = BatchGenerationRuntimePersistencePlan::failed(
            BatchGenerationFailedChapterContext::new(
                Some(&self.chapter_model.id),
                Some(self.chapter_model.chapter_number),
                Some(&self.chapter_model.title),
                self.progress.clone(),
                retry_count,
            ),
            BatchGenerationFailureKind::GenerationError,
            format!("章节{reason}"),
            format!("第{}章{reason}", self.chapter_model.chapter_number),
        );
        failure.runtime_patch = Some(json!({
            "analysis_last_error": analysis_error,
            "analysis_retry_count": analysis_retry,
            "analysis_max_retries": MAX_ANALYSIS_ATTEMPTS,
        }));
        let changed = BatchGenerationStepFailureContext::from_chapter(
            &self.chapter_model,
            &self.progress,
            retry_count,
            super::chapter_commit::CHANGED,
        );
        if analysis_error == super::chapter_commit::CHANGED {
            failure = changed.failure_plan(BatchGenerationFailureKind::GenerationError);
        }
        if failure
            .persist_analysis_failure(db, task_id, key, changed)
            .await
            .is_err()
        {
            tracing::warn!(task_id, "分析失败检查点未提交，停止推进");
        }
        BatchGenerationAttemptProgression::Driver(BatchGenerationRuntimeDriverProgression::Stop)
    }

    async fn story_repair_patch(
        &self,
        db: &DatabaseConnection,
        task_id: &str,
        persisted_runtime_context: BatchGenerationPersistedRuntimeContext,
    ) -> Option<Value> {
        if !persisted_runtime_context.has_workflow_runtime_state() {
            return None;
        }

        let before = self.chapter_model.chapter_number.checked_add(1)?;
        let Ok(quality_summary) = load_recent_batch_story_repair_quality_summary(
            db,
            &self.chapter_model.project_id,
            before,
        )
        .await
        else {
            tracing::warn!(task_id, "读取历史质量摘要失败，保留现有修复上下文");
            return None;
        };
        persisted_runtime_context
            .build_refreshed_runtime_state_preserving_quality(quality_summary.as_ref())
    }
}
