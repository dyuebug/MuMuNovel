use super::{chapter_commit, SingleGenerationRun};
use crate::services::chapters::batch_generation::runtime_state::QueuedGeneration;
use crate::services::chapters::generation::GenerationAttempt;
use sea_orm::{DatabaseConnection, TransactionTrait};
use serde_json::Value;

use crate::services::chapters::analysis::runtime::analyze_generated_chapter_follow_up;
use crate::services::chapters::candidate::route_gateway::ChapterCandidateRouteGatewayConfig;
use crate::services::chapters::generation::execution_contract::{
    build_prompt_overrides_from_compat_options, SingleChapterGenerationExecutionInput,
};
use crate::services::chapters::generation::runtime::{
    generate_and_persist_single_chapter_content_with_candidate_route_gateway,
    ChapterGenerationRuntimeRequest, GeneratedChapterResult,
};
use crate::services::chapters::single_generation::runtime_state::{
    build_single_generation_error_terminal_state,
    build_single_generation_runtime_terminal_checkpoint_projection,
    resolve_single_generation_manual_review_label_from_analysis_payload,
    resolve_single_generation_quality_gate_terminal_state,
    SingleGenerationFollowUpAnalysisDecision, SingleGenerationQualityGateTerminalState,
    SingleGenerationSnapshotStage, SingleGenerationTaskStage,
};

pub(crate) fn append_single_generation_failed_chapter_entry(
    failed_chapters: &Value,
    failed_entry: Option<&Value>,
) -> Value {
    let mut items = failed_chapters.as_array().cloned().unwrap_or_default();
    if let Some(entry) = failed_entry.filter(|entry| entry.is_object()) {
        items.push(entry.clone());
    }
    Value::Array(items)
}

#[derive(Debug, Clone)]
pub(crate) struct SingleGenerationRuntimeLaunchInput {
    pub(crate) chapter_id: String,
    pub(crate) user_id: String,
    pub(crate) execution_input: SingleChapterGenerationExecutionInput,
}

impl SingleGenerationRuntimeLaunchInput {
    pub(crate) async fn execute_generation_with_gateway_config(
        self,
        db: &DatabaseConnection,
        run: Option<&SingleGenerationRun>,
        candidate_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Result<GeneratedChapterResult, String> {
        let Self {
            chapter_id,
            user_id,
            execution_input,
        } = self;
        let SingleChapterGenerationExecutionInput {
            target_word_count,
            compat_options,
            execution_config,
        } = execution_input;
        let crate::services::chapters::generation::execution_contract::PreparedGenerationExecutionConfig {
            ai_config,
            provider_payload,
            role_policy_context,
        } = execution_config;

        let prompt_overrides = build_prompt_overrides_from_compat_options(&compat_options);
        generate_and_persist_single_chapter_content_with_candidate_route_gateway(
            db,
            run,
            &user_id,
            &chapter_id,
            ChapterGenerationRuntimeRequest {
                ai_config,
                target_word_count,
                provider_payload,
                overrides: &prompt_overrides,
                additional_guidance: None,
                gateway_config: candidate_gateway_config,
                role_policy_context,
            },
        )
        .await
    }
}

#[cfg(test)]
pub(crate) fn default_single_generation_candidate_gateway_config(
) -> ChapterCandidateRouteGatewayConfig {
    ChapterCandidateRouteGatewayConfig {
        rust_executor_enabled: false,
        fallback_on_rust_error: true,
        disabled_reason: Some("single generation direct AI fallback remains default".to_string()),
        rollback_boundary: "legacy_single_generation_direct_ai".to_string(),
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SingleGenerationRuntimeLifecyclePlan {
    pub(crate) queued: QueuedGeneration,
    pub(crate) candidate_gateway_config: ChapterCandidateRouteGatewayConfig,
    pub(crate) runtime_input: SingleGenerationRuntimeLaunchInput,
}

impl SingleGenerationRuntimeLifecyclePlan {
    #[cfg(test)]
    pub(crate) fn from_runtime_launch(
        task_id: String,
        runtime_input: SingleGenerationRuntimeLaunchInput,
    ) -> Self {
        Self::from_runtime_launch_with_gateway_config(
            QueuedGeneration::for_test(&task_id),
            runtime_input,
            default_single_generation_candidate_gateway_config(),
        )
    }

    pub(crate) fn from_runtime_launch_with_gateway_config(
        queued: QueuedGeneration,
        runtime_input: SingleGenerationRuntimeLaunchInput,
        candidate_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Self {
        Self {
            queued,
            candidate_gateway_config,
            runtime_input,
        }
    }

    pub(crate) fn spawn(self, db: DatabaseConnection) {
        tokio::spawn(async move {
            if self.execute(&db).await.is_err() {
                tracing::warn!("单章生成已停止，任务状态已变化或保存失败");
            }
        });
    }

    async fn execute(self, db: &DatabaseConnection) -> Result<(), String> {
        let (run, pending) = SingleGenerationTaskStage::persist_runtime_preparation(
            db,
            &self.queued,
            &self.runtime_input.chapter_id,
            &self.runtime_input.user_id,
        )
        .await?;
        let outcome = SingleGenerationRuntimeOutcome {
            run,
            enable_analysis: self
                .runtime_input
                .execution_input
                .compat_options
                .enable_analysis(),
        };
        if pending.is_some() {
            return outcome
                .finish(db, Err(chapter_commit::CHANGED.into()))
                .await;
        }
        let result = self
            .runtime_input
            .execute_generation_with_gateway_config(
                db,
                Some(&outcome.run),
                self.candidate_gateway_config,
            )
            .await;
        outcome.finish(db, result).await
    }

    pub(crate) async fn resume_committed(
        db: &DatabaseConnection,
        queued: &QueuedGeneration,
        chapter_id: &str,
        user_id: &str,
        enable_analysis: bool,
        expected_commit: &Value,
    ) -> Result<(), String> {
        let (run, pending) =
            SingleGenerationTaskStage::persist_runtime_preparation(db, queued, chapter_id, user_id)
                .await?;
        let outcome = SingleGenerationRuntimeOutcome {
            run,
            enable_analysis: enable_analysis && expected_commit.get("analysis_id").is_none(),
        };
        if pending.as_ref() != Some(expected_commit) {
            return outcome
                .finish(db, Err(chapter_commit::CHANGED.into()))
                .await;
        }
        let run = &outcome.run;
        let result = chapter_commit::restore(
            db,
            &run.task_id,
            &run.project_id,
            &run.chapter_id,
            expected_commit,
        )
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result.ok_or_else(|| chapter_commit::CHANGED.to_owned()));
        outcome.finish(db, result).await
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SingleGenerationRuntimeOutcome {
    pub(in crate::services::chapters) run: SingleGenerationRun,
    pub(in crate::services::chapters) enable_analysis: bool,
}

impl SingleGenerationRuntimeOutcome {
    pub(in crate::services::chapters) async fn finish(
        &self,
        db: &DatabaseConnection,
        mut result: Result<GeneratedChapterResult, String>,
    ) -> Result<(), String> {
        // 模型等待不占用事务。重试稿跳过分析，人工复核仍只用于诊断。
        let mut decision = None;
        if let Ok(generated) = &mut result {
            if !super::terminal_state_owner::generated_result_requires_retry_follow_up(generated) {
                decision = self.run_follow_up_analysis(db, generated).await;
            }
        }

        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let task = self.run.lock(&txn).await?;
        if let Ok(generated) = &result {
            if !self.run.can_finalize(&txn, generated).await? {
                result = Err(chapter_commit::CHANGED.into());
            }
        }
        let chapter_id = &self.run.chapter_id;
        let persisted = Some(task.clone());
        let terminal = match &result {
            Ok(generated) => resolve_single_generation_quality_gate_terminal_state(
                &persisted,
                generated,
                decision.as_ref(),
            ),
            Err(error) => Some(build_single_generation_error_terminal_state(
                &persisted, chapter_id, None, None, error,
            )),
        };
        let generated = result.as_ref().ok();
        let chapter_number = generated.map(|r| r.chapter_number);
        let checkpoint = |stage, extra| {
            build_single_generation_runtime_terminal_checkpoint_projection(
                stage,
                chapter_id,
                chapter_number,
                generated.map(|r| r.word_count),
                extra,
                generated,
            )
        };
        let (stage, failure, mut checkpoints) = match terminal {
            Some(SingleGenerationQualityGateTerminalState {
                checkpoint_payload,
                error_message,
                failed_entry,
            }) => (
                SingleGenerationTaskStage::Failed,
                Some((error_message, failed_entry)),
                vec![checkpoint(
                    SingleGenerationSnapshotStage::Failed,
                    Some(checkpoint_payload),
                )],
            ),
            None => (
                SingleGenerationTaskStage::Completed,
                None,
                vec![
                    checkpoint(SingleGenerationSnapshotStage::Finalizing, None),
                    checkpoint(SingleGenerationSnapshotStage::Completed, None),
                ],
            ),
        };
        // 只有校验通过的完成或质量重试可以消费凭据，冲突和异常保留现场。
        if let (Some(_), Some(last)) = (generated, checkpoints.last_mut()) {
            last[chapter_commit::KEY] = Value::Null;
        }
        stage
            .persist_with_checkpoint_payload(
                &txn,
                task,
                chapter_id,
                chapter_number,
                failure,
                checkpoints,
            )
            .await?;
        txn.commit().await.map_err(|e| e.to_string())
    }

    pub(crate) async fn run_follow_up_analysis(
        &self,
        db: &DatabaseConnection,
        generated_result: &mut GeneratedChapterResult,
    ) -> Option<SingleGenerationFollowUpAnalysisDecision> {
        if !self.enable_analysis {
            return None;
        }

        let payload = analyze_generated_chapter_follow_up(
            db,
            &self.run.user_id,
            generated_result,
            GenerationAttempt::Single(&self.run, generated_result.single_commit.as_ref()),
        )
        .await
        .ok()?;
        if let Some(commit) = generated_result.single_commit.as_mut() {
            commit["analysis_id"] = payload["analysis"]["id"].clone();
        }
        resolve_single_generation_manual_review_label_from_analysis_payload(&payload).map(
            |manual_review_label| SingleGenerationFollowUpAnalysisDecision {
                manual_review_label,
                quality_metrics: payload.get("quality_metrics").cloned(),
            },
        )
    }
}
