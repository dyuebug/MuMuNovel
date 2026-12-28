use sea_orm::{DatabaseConnection, DatabaseTransaction, TransactionTrait};
use serde_json::{json, Value};

use super::chapter_commit::{self, pending_commit, AnalysisAttemptKey};
use super::retry_routing_owner::batch_generation_retry_backoff_seconds;
use crate::models::{batch_generation_snapshot, plot_analysis};
use crate::services::chapters::analysis::runtime::trigger_runtime_owner::PreparedChapterAnalysisTriggerExecution;
use crate::services::chapters::analysis::runtime::{
    analyze_generated_chapter_follow_up, prepare_chapter_analysis_execution,
};
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::generation::GenerationAttempt;

use super::{
    build_current_chapter_latest_quality_metrics_from_plot_analysis,
    build_current_chapter_quality_summary_from_plot_analysis, chapter_commit::ChapterAttempt,
    BatchGenerationPersistedRuntimeContext, BatchGenerationRuntimeSession,
};

pub(crate) fn build_batch_generation_follow_up_analysis_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_runtime_state_service::follow_up_analysis_runtime_projection",
        "scope": "follow_up_analysis_attempt_started_completed_retry_and_stop_projection",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state/follow_up_analysis_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime.rs"
        ],
        "behavior_contract": {
            "attempt_entrypoints": [
                "BatchGenerationFollowUpAnalysisPlan::from_generated_result",
                "BatchGenerationFollowUpAnalysisPlan::execute",
                "BatchGenerationAnalysisAttemptPlan::from_generated_result",
                "BatchGenerationAnalysisAttemptPlan::execute",
                "BatchGenerationAnalysisAttemptPlan::resolve_result"
            ],
            "persistence_entrypoints": [
                "BatchGenerationAnalysisStartedPersistencePlan::from_generated_result",
                "BatchGenerationAnalysisStartedPersistencePlan::persist",
                "BatchGenerationAnalysisCompletionPersistencePlan::from_generated_result",
                "BatchGenerationAnalysisCompletionPersistencePlan::persist"
            ],
            "routing_entrypoints": [
                "BatchGenerationAnalysisRoutingPlan::from_analysis_error_message",
                "BatchGenerationAnalysisRoutingPlan::persist_and_resolve",
                "should_stop_batch_generation_analysis_without_retry",
                "format_analysis_error_message"
            ],
            "analysis_gateways": [
                "prepare_chapter_analysis_execution",
                "analyze_generated_chapter_follow_up"
            ],
            "analysis_runtime_fields": [
                "analysis_task_message",
                "analysis_task_progress",
                "analysis_last_error",
                "analysis_retry_count",
                "analysis_max_retries",
                "last_event",
                "last_message",
                "phase",
                "progress"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_runtime_state_service"
        ],
        "analysis_runtime_owner_contract": crate::services::chapters::analysis::runtime::build_chapter_analysis_runtime_owner_contract(),
        "snapshot_persistence_owner_contract": crate::services::chapters::generation::runtime::snapshot_persistence_owner::build_chapter_generation_snapshot_owner_contract(),
        "quality_runtime_owner_contract": crate::services::chapters::generation::runtime::quality_runtime_context_owner::build_generation_quality_runtime_owner_contract(),
        "validation_boundary": [
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test api::system::health",
            "cargo check"
        ],
        "rollback_boundary": {
            "source_map_policy": "batch_generation_follow_up_analysis_owner_is_rust_only_and_surviving_analysis_runtime_surfaces_are_tracked_by_external_analysis_contracts",
            "runtime_state_keys": [
                "analysis_task_message",
                "analysis_task_progress",
                "analysis_last_error",
                "analysis_retry_count",
                "analysis_max_retries"
            ]
        }
    })
}

pub(super) const MAX_ANALYSIS_ATTEMPTS: i32 = 3;

#[derive(Debug)]
pub(super) enum FollowUpAnalysisError {
    Analysis {
        message: String,
        key: AnalysisAttemptKey,
    },
    Checkpoint,
    Changed,
}

impl FollowUpAnalysisError {
    // 回调期间的正文冲突也必须带回原分析身份，由终态事务再次核对。
    fn callback(message: String, key: AnalysisAttemptKey) -> Self {
        if message == chapter_commit::CHANGED {
            Self::Analysis { message, key }
        } else {
            Self::Checkpoint
        }
    }

    fn progress(error: String) -> Self {
        if error == chapter_commit::CHANGED {
            Self::Changed
        } else {
            Self::Checkpoint
        }
    }
}

pub(super) enum AnalysisStart {
    Run(Option<PreparedChapterAnalysisTriggerExecution>),
    Restored(Option<Value>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationAnalysisCompletionPersistencePlan {
    pub(crate) current_quality_snapshot: Option<Value>,
    pub(crate) completed_snapshot: Value,
}

impl BatchGenerationAnalysisCompletionPersistencePlan {
    pub(super) fn from_generated_result(
        snapshot: Option<batch_generation_snapshot::Model>,
        generated: &GeneratedChapterResult,
        expected_retry: Option<i32>,
        analysis: Option<plot_analysis::Model>,
    ) -> Result<Option<Self>, FollowUpAnalysisError> {
        use FollowUpAnalysisError::Checkpoint;
        if analysis
            .as_ref()
            .is_some_and(|row| row.chapter_id != generated.chapter_id)
        {
            return Err(Checkpoint);
        }
        // 恢复沿用凭据中的分析轮次。刚完成的调用还必须匹配发起时的轮次。
        let commit = pending_commit(snapshot.as_ref());
        let retry = if let Some(commit) = commit {
            let row = analysis.as_ref().ok_or(Checkpoint)?;
            let (retry, published) =
                chapter_commit::verify_analysis(commit, row).ok_or(Checkpoint)?;
            if expected_retry.is_some_and(|expected| retry != expected) {
                return Err(Checkpoint);
            }
            // 即使已经发布，也必须先验证原记录，不能仅凭标记跳过分析。
            if published {
                return Ok(None);
            }
            retry
        } else {
            expected_retry.ok_or(Checkpoint)?
        };
        let mut completed_snapshot =
            build_batch_generation_analysis_completed_snapshot(generated, retry);
        if let Some(commit) = commit {
            let mut published = commit.clone();
            published["analysis"]["published"] = json!(true);
            completed_snapshot[chapter_commit::KEY] = published;
        }
        let current_quality_snapshot = analysis.and_then(|row| {
            let summary = build_current_chapter_quality_summary_from_plot_analysis(&row)?;
            let metrics =
                build_current_chapter_latest_quality_metrics_from_plot_analysis(&row, &summary);
            let context = BatchGenerationPersistedRuntimeContext::from_snapshot(snapshot);
            Some(context.build_current_chapter_quality_runtime_snapshot(&summary, Some(&metrics)))
        });
        Ok(Some(Self {
            current_quality_snapshot,
            completed_snapshot,
        }))
    }

    pub(super) async fn persist(
        self,
        txn: DatabaseTransaction,
        batch_task_id: &str,
    ) -> Result<Option<Value>, FollowUpAnalysisError> {
        // 评分、历史、完成事件和发布标记必须一起提交。
        let patch = super::merge_batch_generation_runtime_state(
            self.current_quality_snapshot.clone(),
            self.completed_snapshot,
        );
        super::upsert_batch_generation_runtime_snapshot(&txn, batch_task_id, patch)
            .await
            .map_err(|_| FollowUpAnalysisError::Checkpoint)?;
        txn.commit()
            .await
            .map_err(|_| FollowUpAnalysisError::Checkpoint)?;
        Ok(self.current_quality_snapshot)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BatchGenerationAnalysisStartedPersistencePlan {
    pub(crate) started_snapshot: Value,
}

impl BatchGenerationAnalysisStartedPersistencePlan {
    pub(crate) fn from_generated_result(
        analysis_task_id: Option<&str>,
        generated: &GeneratedChapterResult,
        analysis_retry_count: i32,
    ) -> Self {
        Self {
            started_snapshot: build_batch_generation_analysis_started_snapshot(
                analysis_task_id,
                generated,
                analysis_retry_count,
            ),
        }
    }

    async fn persist(
        self,
        txn: DatabaseTransaction,
        batch_task_id: &str,
    ) -> Result<(), FollowUpAnalysisError> {
        super::upsert_batch_generation_runtime_snapshot(&txn, batch_task_id, self.started_snapshot)
            .await
            .map_err(|_| FollowUpAnalysisError::Checkpoint)?;
        txn.commit()
            .await
            .map_err(|_| FollowUpAnalysisError::Checkpoint)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationAnalysisRoutingPlan {
    Retry {
        retry_snapshot: Value,
        next_retry_count: i32,
        wait_seconds: u64,
    },
    Stop {
        error_message: String,
    },
}

impl BatchGenerationAnalysisRoutingPlan {
    pub(crate) fn from_analysis_error_message(
        chapter_number: i32,
        error_message: String,
        analysis_retry_count: i32,
    ) -> Self {
        if should_stop_batch_generation_analysis_without_retry(&error_message) {
            return Self::Stop { error_message };
        }

        if analysis_retry_count < MAX_ANALYSIS_ATTEMPTS - 1 {
            let next_retry_count = analysis_retry_count + 1;
            let wait_seconds = batch_generation_retry_backoff_seconds(next_retry_count);
            return Self::Retry {
                retry_snapshot: json!({
                    "last_event": "analysis_retry",
                    "last_message": format!("第 {} 章分析失败，准备重试", chapter_number),
                    "progress": 85,
                    "phase": "parsing",
                    "analysis_task_message": format!("第 {} 章分析失败，准备重试", chapter_number),
                    "analysis_task_progress": 85,
                    "analysis_last_error": error_message,
                    "analysis_retry_count": next_retry_count,
                    "analysis_max_retries": MAX_ANALYSIS_ATTEMPTS,
                }),
                next_retry_count,
                wait_seconds,
            };
        }

        Self::Stop { error_message }
    }

    pub(super) async fn persist_and_resolve(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        key: AnalysisAttemptKey,
    ) -> Result<(), FollowUpAnalysisError> {
        match self {
            Self::Retry {
                retry_snapshot,
                next_retry_count,
                wait_seconds,
            } => {
                if key.retry_count.checked_add(1) != Some(next_retry_count) {
                    return Err(FollowUpAnalysisError::Checkpoint);
                }
                if let Err(message) = attempt
                    .persist_analysis_retry(db, &key, retry_snapshot)
                    .await
                {
                    return Err(FollowUpAnalysisError::callback(message, key));
                }
                // 分析只推进快照内的分析次数，任务行仍是原生成尝试。
                GenerationAttempt::Batch(attempt)
                    .wait_for_backoff(db, wait_seconds)
                    .await
                    .map_err(FollowUpAnalysisError::progress)
            }
            BatchGenerationAnalysisRoutingPlan::Stop { error_message } => {
                Err(FollowUpAnalysisError::Analysis {
                    message: error_message,
                    key,
                })
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BatchGenerationAnalysisAttemptResolution {
    Completed(Option<Value>),
    Retry,
}

pub(crate) fn should_stop_batch_generation_analysis_without_retry(error_message: &str) -> bool {
    matches!(
        error_message,
        "章节不存在或内容为空"
            | "章节或项目已删除，无法继续分析"
            | "Chapter or project was deleted before analysis"
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BatchGenerationAnalysisAttemptPlan {
    pub(crate) generated_result: GeneratedChapterResult,
    pub(crate) analysis_retry_count: i32,
}

impl BatchGenerationAnalysisAttemptPlan {
    pub(crate) fn from_generated_result(
        generated_result: &GeneratedChapterResult,
        analysis_retry_count: i32,
    ) -> Self {
        Self {
            generated_result: generated_result.clone(),
            analysis_retry_count,
        }
    }

    // 首次启动和退避后的重试都在任务锁内领取，不能覆盖已经启动的分析。
    fn check_start(
        &self,
        snapshot: Option<&batch_generation_snapshot::Model>,
    ) -> Result<(), FollowUpAnalysisError> {
        use FollowUpAnalysisError::Checkpoint;
        let state = snapshot
            .and_then(|s| s.workflow_runtime_state.as_ref())
            .ok_or(Checkpoint)?;
        if pending_commit(snapshot).is_some_and(|c| c.get("analysis").is_some())
            || !(0..MAX_ANALYSIS_ATTEMPTS).contains(&self.analysis_retry_count)
        {
            return Err(Checkpoint);
        }
        let allowed = match state["last_event"].as_str() {
            Some("analysis_started" | "analysis_completed") => false,
            Some("analysis_retry") => {
                self.analysis_retry_count > 0
                    && state["analysis_retry_count"] == self.analysis_retry_count
                    && state["analysis_started_chapter_id"] == self.generated_result.chapter_id
            }
            _ => self.analysis_retry_count == 0,
        };
        allowed.then_some(()).ok_or(Checkpoint)
    }

    pub(super) async fn persist_started(
        &self,
        db: &impl TransactionTrait,
        attempt: &ChapterAttempt<'_>,
    ) -> Result<AnalysisStart, FollowUpAnalysisError> {
        use FollowUpAnalysisError::Checkpoint;
        if self.generated_result.chapter_id != attempt.chapter_id {
            return Err(Checkpoint);
        }
        // 先锁批次，再创建分析任务并关联检查点。模型调用在提交之后执行。
        let (mut txn, snapshot) = attempt
            .begin_analysis_progress(db)
            .await
            .map_err(FollowUpAnalysisError::progress)?;
        if let Some(commit) =
            pending_commit(snapshot.as_ref()).filter(|c| c.get("analysis").is_some())
        {
            // 恢复只认与正文同一份凭据中的分析 ID，不按时间或章节推测。
            let analysis = chapter_commit::load_linked_analysis(&txn, commit)
                .await
                .map_err(|_| Checkpoint)?
                .ok_or(Checkpoint)?;
            let Some(plan) =
                BatchGenerationAnalysisCompletionPersistencePlan::from_generated_result(
                    snapshot,
                    &self.generated_result,
                    None,
                    Some(analysis),
                )?
            else {
                txn.commit().await.map_err(|_| Checkpoint)?;
                return Ok(AnalysisStart::Restored(None));
            };
            let quality = plan.persist(txn, attempt.task_id).await?;
            return Ok(AnalysisStart::Restored(quality));
        }
        self.check_start(snapshot.as_ref())?;
        let prepared =
            match prepare_chapter_analysis_execution(&txn, attempt.chapter_id, attempt.user_id)
                .await
            {
                Ok(task) => Some(task),
                Err(_) => {
                    // PostgreSQL 语句失败后原事务不能继续写，回退直接分析前重新核对执行权。
                    txn.rollback().await.map_err(|_| Checkpoint)?;
                    let (next, snapshot) = attempt
                        .begin_analysis_progress(db)
                        .await
                        .map_err(FollowUpAnalysisError::progress)?;
                    self.check_start(snapshot.as_ref())?;
                    txn = next;
                    None
                }
            };
        BatchGenerationAnalysisStartedPersistencePlan::from_generated_result(
            prepared.as_ref().map(|item| item.task_id()),
            &self.generated_result,
            self.analysis_retry_count,
        )
        .persist(txn, attempt.task_id)
        .await?;
        Ok(AnalysisStart::Run(prepared))
    }

    pub(super) async fn execute(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
    ) -> Result<BatchGenerationAnalysisAttemptResolution, FollowUpAnalysisError> {
        let prepared_analysis = match self.persist_started(db, attempt).await? {
            AnalysisStart::Run(prepared) => prepared,
            AnalysisStart::Restored(quality) => {
                return Ok(BatchGenerationAnalysisAttemptResolution::Completed(quality))
            }
        };

        let generated_result = self.generated_result;
        let key = AnalysisAttemptKey {
            task_id: prepared_analysis
                .as_ref()
                .map(|task| task.task_id().to_owned()),
            retry_count: self.analysis_retry_count,
        };

        let analysis = attempt.for_analysis(&key);
        let result = if let Some(prepared_analysis) = prepared_analysis {
            prepared_analysis
                .execute(db, attempt.user_id, Some(&analysis))
                .await
        } else {
            analyze_generated_chapter_follow_up(
                db,
                attempt.user_id,
                &generated_result,
                GenerationAttempt::Batch(&analysis),
            )
            .await
            .map_err(|error| format_analysis_error_message(&error))
        };

        Self::resolve_result(db, attempt, &generated_result, key, result).await
    }

    pub(super) async fn resolve_result(
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        generated_result: &GeneratedChapterResult,
        key: AnalysisAttemptKey,
        result: Result<Value, String>,
    ) -> Result<BatchGenerationAnalysisAttemptResolution, FollowUpAnalysisError> {
        match result {
            Ok(mut result) => {
                let mut analysis: Option<plot_analysis::Model> = result
                    .get_mut("analysis")
                    .map(|record| serde_json::from_value(record.take()))
                    .transpose()
                    .map_err(|_| FollowUpAnalysisError::Checkpoint)?;
                if generated_result.chapter_id != attempt.chapter_id {
                    return Err(FollowUpAnalysisError::Checkpoint);
                }
                let (txn, snapshot) = attempt
                    .for_analysis(&key)
                    .begin_analysis_progress(db)
                    .await
                    .map_err(FollowUpAnalysisError::progress)?;
                if let Some(commit) = pending_commit(snapshot.as_ref()) {
                    // 回调必须属于本次分析。与恢复路径一样，评分以事务内回读的记录为准。
                    let returned = analysis.as_ref().ok_or(FollowUpAnalysisError::Checkpoint)?;
                    chapter_commit::verify_analysis(commit, returned)
                        .ok_or(FollowUpAnalysisError::Checkpoint)?;
                    analysis = chapter_commit::load_linked_analysis(&txn, commit)
                        .await
                        .map_err(|_| FollowUpAnalysisError::Checkpoint)?;
                }
                let quality =
                    BatchGenerationAnalysisCompletionPersistencePlan::from_generated_result(
                        snapshot,
                        generated_result,
                        Some(key.retry_count),
                        analysis,
                    )?
                    .ok_or(FollowUpAnalysisError::Checkpoint)?
                    .persist(txn, attempt.task_id)
                    .await?;
                Ok(BatchGenerationAnalysisAttemptResolution::Completed(quality))
            }
            Err(error) if error == chapter_commit::STALE || error == chapter_commit::CHANGED => {
                Err(FollowUpAnalysisError::callback(error, key))
            }
            Err(error_message) => {
                BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
                    generated_result.chapter_number,
                    error_message,
                    key.retry_count,
                )
                .persist_and_resolve(db, attempt, key)
                .await?;
                Ok(BatchGenerationAnalysisAttemptResolution::Retry)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BatchGenerationFollowUpAnalysisPlan {
    pub(crate) generated_result: GeneratedChapterResult,
}

impl BatchGenerationFollowUpAnalysisPlan {
    pub(crate) fn from_generated_result(generated_result: &GeneratedChapterResult) -> Self {
        Self {
            generated_result: generated_result.clone(),
        }
    }

    pub(super) async fn execute(
        self,
        db: &DatabaseConnection,
        attempt: &ChapterAttempt<'_>,
        session: &BatchGenerationRuntimeSession,
    ) -> Result<Option<Value>, FollowUpAnalysisError> {
        if !session.compat_options.enable_analysis() {
            return Ok(None);
        }

        for analysis_retry_count in 0..MAX_ANALYSIS_ATTEMPTS {
            match BatchGenerationAnalysisAttemptPlan::from_generated_result(
                &self.generated_result,
                analysis_retry_count,
            )
            .execute(db, attempt)
            .await?
            {
                BatchGenerationAnalysisAttemptResolution::Completed(current_quality_snapshot) => {
                    return Ok(current_quality_snapshot);
                }
                BatchGenerationAnalysisAttemptResolution::Retry => {
                    continue;
                }
            }
        }

        // 最后一次失败由 Stop 处理，缺少对应检查点时不能合成失败终态。
        Err(FollowUpAnalysisError::Checkpoint)
    }
}

pub(crate) fn build_batch_generation_analysis_completed_snapshot(
    generated: &GeneratedChapterResult,
    analysis_retry_count: i32,
) -> Value {
    json!({
        "last_event": "analysis_completed",
        "last_message": format!("第 {} 章分析完成", generated.chapter_number),
        "progress": 100,
        "analysis_task_message": format!("第 {} 章分析完成", generated.chapter_number),
        "analysis_task_progress": 100,
        "analysis_last_error": Value::Null,
        "analysis_retry_count": analysis_retry_count,
        "analysis_max_retries": MAX_ANALYSIS_ATTEMPTS,
    })
}

pub(crate) fn build_batch_generation_analysis_started_snapshot(
    analysis_task_id: Option<&str>,
    generated: &GeneratedChapterResult,
    analysis_retry_count: i32,
) -> Value {
    json!({
        "last_event": "analysis_started",
        "last_message": "正在分析章节",
        "progress": 85,
        "phase": "parsing",
        "analysis_task_id": analysis_task_id,
        "analysis_task_message": format!("第 {} 章分析任务已启动", generated.chapter_number),
        "analysis_task_progress": 85,
        "analysis_started_chapter_id": generated.chapter_id,
        "analysis_started_chapter_number": generated.chapter_number,
        "analysis_started_at": chrono::Utc::now().to_rfc3339(),
        "analysis_retry_count": analysis_retry_count,
        "analysis_max_retries": MAX_ANALYSIS_ATTEMPTS,
    })
}

pub(crate) fn format_analysis_error_message(
    error: &crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError,
) -> String {
    match error {
        crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError::ChapterEmpty => {
            "章节不存在或内容为空".to_string()
        }
        crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError::ProjectMissing => {
            "章节或项目已删除，无法继续分析".to_string()
        }
        crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError::Internal(message) => {
            message.clone()
        }
    }
}
