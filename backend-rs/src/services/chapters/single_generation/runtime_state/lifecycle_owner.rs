use super::SingleGenerationRun;
use sea_orm::{DatabaseConnection, TransactionTrait};
use serde_json::Value;

use crate::models::batch_generation_task;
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
    pub(crate) task_id: String,
    pub(crate) chapter_id: String,
    pub(crate) runtime_user_id: String,
    pub(crate) enable_analysis: bool,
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
            task_id,
            runtime_input,
            default_single_generation_candidate_gateway_config(),
        )
    }

    pub(crate) fn from_runtime_launch_with_gateway_config(
        task_id: String,
        runtime_input: SingleGenerationRuntimeLaunchInput,
        candidate_gateway_config: ChapterCandidateRouteGatewayConfig,
    ) -> Self {
        let chapter_id = runtime_input.chapter_id.clone();
        let runtime_user_id = runtime_input.user_id.clone();
        let enable_analysis = runtime_input
            .execution_input
            .compat_options
            .enable_analysis();

        Self {
            task_id,
            chapter_id,
            runtime_user_id,
            enable_analysis,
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
        let run = SingleGenerationTaskStage::persist_runtime_preparation(
            db,
            &self.task_id,
            &self.chapter_id,
            &self.runtime_user_id,
        )
        .await?;
        let outcome = SingleGenerationRuntimeOutcome {
            run,
            enable_analysis: self.enable_analysis,
        };
        match self
            .runtime_input
            .execute_generation_with_gateway_config(
                db,
                Some(&outcome.run),
                self.candidate_gateway_config,
            )
            .await
        {
            Ok(result) => outcome.persist_generated_result(db, &result).await,
            Err(error) => outcome.persist_failed_generation(db, error).await,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct SingleGenerationRuntimeOutcome {
    pub(super) run: SingleGenerationRun,
    pub(super) enable_analysis: bool,
}

impl SingleGenerationRuntimeOutcome {
    async fn persist_generated_result(
        &self,
        db: &DatabaseConnection,
        generated_result: &GeneratedChapterResult,
    ) -> Result<(), String> {
        let persisted_task = Some(self.load_task(db).await?);
        if let Some(terminal_state) = resolve_single_generation_quality_gate_terminal_state(
            &persisted_task,
            generated_result,
            None,
        ) {
            return self
                .persist_quality_gate_terminal_generation(db, generated_result, terminal_state)
                .await;
        }

        if let Some(analysis_decision) = self.run_follow_up_analysis(db, generated_result).await {
            if let Some(terminal_state) = resolve_single_generation_quality_gate_terminal_state(
                &persisted_task,
                generated_result,
                Some(&analysis_decision),
            ) {
                return self
                    .persist_quality_gate_terminal_generation(db, generated_result, terminal_state)
                    .await;
            }
        }

        self.persist_completed_generation(db, generated_result)
            .await
    }

    async fn persist_failed_generation(
        &self,
        db: &DatabaseConnection,
        error: String,
    ) -> Result<(), String> {
        let persisted_task = Some(self.load_task(db).await?);
        let terminal_state = build_single_generation_error_terminal_state(
            &persisted_task,
            &self.run.chapter_id,
            None,
            None,
            &error,
        );

        self.persist_quality_gate_terminal_generation_without_result(db, terminal_state)
            .await
    }

    pub(crate) async fn run_follow_up_analysis(
        &self,
        db: &DatabaseConnection,
        generated_result: &GeneratedChapterResult,
    ) -> Option<SingleGenerationFollowUpAnalysisDecision> {
        if !self.enable_analysis {
            return None;
        }

        analyze_generated_chapter_follow_up(db, &self.run.user_id, generated_result, None)
            .await
            .ok()
            .and_then(|payload| {
                resolve_single_generation_manual_review_label_from_analysis_payload(&payload).map(
                    |manual_review_label| SingleGenerationFollowUpAnalysisDecision {
                        manual_review_label,
                        quality_metrics: payload.get("quality_metrics").cloned(),
                    },
                )
            })
    }

    async fn persist_quality_gate_terminal_generation(
        &self,
        db: &DatabaseConnection,
        generated_result: &GeneratedChapterResult,
        terminal_state: SingleGenerationQualityGateTerminalState,
    ) -> Result<(), String> {
        let chapter_number = Some(generated_result.chapter_number);
        let word_count = Some(generated_result.word_count);
        self.persist_quality_gate_terminal_generation_inner(
            db,
            &generated_result.chapter_id,
            chapter_number,
            word_count,
            Some(generated_result),
            terminal_state,
        )
        .await
    }

    async fn persist_quality_gate_terminal_generation_without_result(
        &self,
        db: &DatabaseConnection,
        terminal_state: SingleGenerationQualityGateTerminalState,
    ) -> Result<(), String> {
        self.persist_quality_gate_terminal_generation_inner(
            db,
            &self.run.chapter_id,
            None,
            None,
            None,
            terminal_state,
        )
        .await
    }

    async fn persist_quality_gate_terminal_generation_inner(
        &self,
        db: &DatabaseConnection,
        chapter_id: &str,
        chapter_number: Option<i32>,
        word_count: Option<i32>,
        generated_result: Option<&GeneratedChapterResult>,
        terminal_state: SingleGenerationQualityGateTerminalState,
    ) -> Result<(), String> {
        let SingleGenerationQualityGateTerminalState {
            checkpoint_payload,
            error_message,
            failed_entry,
        } = terminal_state;
        let merged_checkpoint_payload =
            build_single_generation_runtime_terminal_checkpoint_projection(
                SingleGenerationSnapshotStage::Failed,
                chapter_id,
                chapter_number,
                word_count,
                Some(checkpoint_payload),
                generated_result,
            );
        SingleGenerationTaskStage::Failed
            .persist_with_checkpoint_payload(
                db,
                &self.run,
                chapter_number,
                Some((error_message, failed_entry)),
                [merged_checkpoint_payload],
            )
            .await
    }

    async fn persist_completed_generation(
        &self,
        db: &DatabaseConnection,
        generated_result: &GeneratedChapterResult,
    ) -> Result<(), String> {
        let GeneratedChapterResult {
            chapter_id,
            chapter_number,
            word_count,
            ..
        } = generated_result;
        let finalizing_checkpoint = build_single_generation_runtime_terminal_checkpoint_projection(
            SingleGenerationSnapshotStage::Finalizing,
            chapter_id,
            Some(*chapter_number),
            Some(*word_count),
            None,
            Some(generated_result),
        );
        let completed_checkpoint = build_single_generation_runtime_terminal_checkpoint_projection(
            SingleGenerationSnapshotStage::Completed,
            chapter_id,
            Some(*chapter_number),
            Some(*word_count),
            None,
            Some(generated_result),
        );

        SingleGenerationTaskStage::Completed
            .persist_with_checkpoint_payload(
                db,
                &self.run,
                Some(*chapter_number),
                None,
                [finalizing_checkpoint, completed_checkpoint],
            )
            .await
    }

    async fn load_task(
        &self,
        db: &DatabaseConnection,
    ) -> Result<batch_generation_task::Model, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let task = self.run.lock(&txn).await?;
        txn.commit().await.map_err(|e| e.to_string())?;
        Ok(task)
    }
}
