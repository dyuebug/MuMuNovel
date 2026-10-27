use sea_orm::DatabaseConnection;
use serde_json::{json, Value};

use crate::{
    models::novel_autopilot_run,
    services::{
        chapter_candidate_route_gateway_service::ChapterCandidateRouteGatewayConfig,
        chapter_generation_execution_contract_service::prepare_role_aware_generation_execution_config,
        chapter_repair_generation_service::{
            generate_chapter_repair_candidate_for_autopilot,
            AutopilotChapterRepairGenerationRequest, ChapterRepairCandidate,
            ChapterRepairGenerationError,
        },
        cooperative_cancellation_service::CooperativeCancellationToken,
        generation_contract_service::GenerationIntentKind,
    },
    tasks::types::TaskRecord,
};

use super::{
    chapter_repair_repository::{
        NovelAutopilotChapterRepairCommit, NovelAutopilotChapterRepairFailureEvidence,
    },
    failure_diagnostic::{NovelAutopilotFailureDiagnostic, NovelAutopilotFailureDomain},
    output_observer::NovelAutopilotOutputObserver,
    quality_diagnostic::build_safe_quality_diagnostic,
    repository::{
        ChapterBusinessSnapshot, ClaimedNovelAutopilotStep, NovelAutopilotManualReviewCandidate,
        NovelAutopilotRepository, NovelAutopilotRepositoryError,
    },
    router::AutopilotStepPlan,
    types::{
        NovelAutopilotFailureCounterKind, NovelAutopilotQualityDecision, NovelAutopilotRunConfig,
        NovelAutopilotStepStatus, NovelAutopilotStepType,
    },
};

const CHAPTER_REPAIR_FACTS_INVALID: &str = "chapter_repair_context_invalid";
const CHAPTER_REPAIR_QUALITY_RETRY: &str = "chapter_repair_quality_retry";
const CHAPTER_REPAIR_QUALITY_AUTO_REPAIR: &str = "chapter_repair_quality_auto_repair";
const CHAPTER_REPAIR_MANUAL_REVIEW: &str = "chapter_repair_manual_review";
const CHAPTER_REPAIR_BUSINESS_DATA_CHANGED: &str = "chapter_repair_business_data_changed";

#[derive(Debug)]
pub(crate) enum ChapterRepairAdapterError {
    Cancelled,
    Repository(NovelAutopilotRepositoryError),
}

impl ChapterRepairAdapterError {
    pub(crate) const fn code(&self) -> &'static str {
        match self {
            Self::Cancelled => "chapter_repair_cancelled",
            Self::Repository(error) => error.code(),
        }
    }
}

#[derive(Debug)]
pub(crate) enum ChapterRepairAdapterOutcome {
    StepCompleted {
        result: Value,
        run: Box<novel_autopilot_run::Model>,
    },
    WaitingHuman {
        result: Value,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChapterRepairQualityRoute {
    Accept,
    Retry(NovelAutopilotQualityDecision),
    ManualReview,
}

#[derive(Clone, Copy)]
pub(crate) struct ChapterRepairStepContext<'a> {
    db: &'a DatabaseConnection,
    record: &'a TaskRecord,
    step: &'a AutopilotStepPlan,
}

impl<'a> ChapterRepairStepContext<'a> {
    pub(crate) const fn new(
        db: &'a DatabaseConnection,
        record: &'a TaskRecord,
        step: &'a AutopilotStepPlan,
    ) -> Self {
        Self { db, record, step }
    }
}

struct ChapterRepairFailureInput<'a> {
    reason_code: &'a str,
    failure_counter_kind: NovelAutopilotFailureCounterKind,
    waiting_human: bool,
    quality_decision: Option<NovelAutopilotQualityDecision>,
    candidate_evidence: Option<NovelAutopilotChapterRepairFailureEvidence>,
    failure_diagnostic: Option<NovelAutopilotFailureDiagnostic>,
}

impl<'a> ChapterRepairFailureInput<'a> {
    fn manual_review_context(
        reason_code: &'a str,
        failure_diagnostic: NovelAutopilotFailureDiagnostic,
    ) -> Self {
        Self {
            reason_code,
            failure_counter_kind: NovelAutopilotFailureCounterKind::None,
            waiting_human: true,
            quality_decision: Some(NovelAutopilotQualityDecision::ManualReview),
            candidate_evidence: None,
            failure_diagnostic: Some(failure_diagnostic),
        }
    }
}

pub(crate) async fn execute_chapter_repair_step(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    config: &NovelAutopilotRunConfig,
    additional_guidance: Option<&str>,
    gateway_config: &ChapterCandidateRouteGatewayConfig,
    output_observer: &NovelAutopilotOutputObserver,
    cancellation_token: &CooperativeCancellationToken,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    ensure_not_cancelled(cancellation_token)?;
    let (Some(chapter_id), Some(chapter_number)) = (
        context.step.chapter_id.as_deref(),
        context.step.chapter_number,
    ) else {
        return finish_failure(
            context,
            claimed,
            ChapterRepairFailureInput::manual_review_context(
                CHAPTER_REPAIR_FACTS_INVALID,
                NovelAutopilotFailureDiagnostic::context_invalid("invalid_input"),
            ),
        )
        .await;
    };

    let expected_chapter =
        ChapterBusinessSnapshot::load(context.db, &claimed.run.project_id, chapter_id)
            .await
            .map_err(ChapterRepairAdapterError::Repository)?;
    if !expected_chapter.matches_chapter_reference(chapter_id, chapter_number)
        || !expected_chapter.has_non_empty_content()
        || claimed.step.chapter_id.as_deref() != Some(chapter_id)
        || claimed.step.chapter_number != Some(expected_chapter.chapter_number)
    {
        return finish_failure(
            context,
            claimed,
            ChapterRepairFailureInput::manual_review_context(
                CHAPTER_REPAIR_FACTS_INVALID,
                NovelAutopilotFailureDiagnostic::context_invalid("invalid_input"),
            ),
        )
        .await;
    }

    let execution_config = match prepare_role_aware_generation_execution_config(
        context.db,
        &context.record.user_id,
        GenerationIntentKind::ChapterRepair,
        None,
    )
    .await
    {
        Ok(execution_config) => execution_config,
        Err(error) => {
            let diagnostic = NovelAutopilotFailureDiagnostic::configuration_failure(
                "execution_config_failed",
                Some(&error),
            );
            let reason_code = diagnostic.reason_code(NovelAutopilotFailureDomain::ChapterRepair);
            return finish_provider_failure(
                context,
                claimed,
                config,
                &reason_code,
                Some(diagnostic),
            )
            .await;
        }
    };
    ensure_not_cancelled(cancellation_token)?;

    let generated = match generate_chapter_repair_candidate_for_autopilot(
        context.db,
        AutopilotChapterRepairGenerationRequest {
            user_id: &context.record.user_id,
            chapter_id,
            run_id: &claimed.run.id,
            run_epoch: claimed.run.epoch,
            execution_config,
            additional_guidance,
            gateway_config: gateway_config.clone(),
            cancellation_token: Some(cancellation_token),
        },
    )
    .await
    {
        Ok(generated) => generated,
        Err(ChapterRepairGenerationError::Cancelled) => {
            return Err(ChapterRepairAdapterError::Cancelled)
        }
        Err(error) => {
            let diagnostic = error.failure_diagnostic();
            let reason_code = diagnostic.reason_code(NovelAutopilotFailureDomain::ChapterRepair);
            tracing::warn!(
                event = "novel_book_autopilot_chapter_repair_generation_failed",
                error_code = error.code(),
                reason_code = %reason_code,
                failure_category = diagnostic.category.as_str(),
                provider = diagnostic.provider.as_deref(),
                model = diagnostic.model.as_deref(),
                http_status = diagnostic.http_status,
                retryable = diagnostic.retryable,
                run_id = %claimed.run.id,
                step_id = %claimed.step.id,
                attempt = claimed.step.attempt,
                background_task_id = %context.record.task_id,
                chapter_id,
                chapter_number,
                "durable chapter repair candidate generation failed"
            );
            return finish_provider_failure(
                context,
                claimed,
                config,
                &reason_code,
                Some(diagnostic),
            )
            .await;
        }
    };
    ensure_not_cancelled(cancellation_token)?;
    output_observer.content(generated.content.clone()).await;

    if generated.chapter_id != chapter_id
        || generated.chapter_number != expected_chapter.chapter_number
    {
        return finish_failure(
            context,
            claimed,
            ChapterRepairFailureInput::manual_review_context(
                CHAPTER_REPAIR_FACTS_INVALID,
                NovelAutopilotFailureDiagnostic::context_invalid("invalid_result"),
            ),
        )
        .await;
    }

    match route_quality_action(generated.quality_gate_action.as_deref()) {
        ChapterRepairQualityRoute::Accept => {
            commit_accepted_repair(context, claimed, expected_chapter, generated).await
        }
        ChapterRepairQualityRoute::Retry(decision) => {
            finish_quality_failure(
                context,
                claimed,
                config,
                &expected_chapter,
                generated,
                decision,
            )
            .await
        }
        ChapterRepairQualityRoute::ManualReview => {
            persist_manual_review_candidate(context, claimed, &expected_chapter, generated).await
        }
    }
}

async fn persist_manual_review_candidate(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    expected_chapter: &ChapterBusinessSnapshot,
    generated: ChapterRepairCandidate,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    let word_count = generated.word_count;
    let quality_metrics = generated.quality_metrics.clone();
    let quality_gate_action = generated.quality_gate_action.clone();
    let quality_gate_message = generated.quality_gate_message.clone();
    let terminal = NovelAutopilotRepository::persist_chapter_manual_review_candidate(
        context.db,
        &claimed.step.id,
        &context.record.user_id,
        claimed.run.version,
        claimed.run.epoch,
        &context.step.step_key,
        NovelAutopilotStepType::ChapterRepair,
        Some(&context.record.task_id),
        expected_chapter,
        NovelAutopilotStepStatus::Failed,
        CHAPTER_REPAIR_MANUAL_REVIEW,
        NovelAutopilotManualReviewCandidate {
            content: generated.content,
            word_count,
            result_digest: generated.content_digest,
            quality_metrics: quality_metrics.clone(),
            quality_gate_action: quality_gate_action.clone(),
            quality_gate_message: quality_gate_message.clone(),
        },
    )
    .await
    .map_err(ChapterRepairAdapterError::Repository)?;
    let quality_diagnostics = build_safe_quality_diagnostic(
        quality_metrics.as_ref(),
        quality_gate_action.as_deref(),
        terminal.step.result_digest.as_deref(),
    );

    Ok(ChapterRepairAdapterOutcome::WaitingHuman {
        result: json!({
            "run_id": terminal.run.id,
            "run_status": terminal.run.status,
            "run_epoch": terminal.run.epoch,
            "run_version": terminal.run.version,
            "dispatch_status": "waiting_human",
            "reason_code": CHAPTER_REPAIR_MANUAL_REVIEW,
            "step_id": terminal.step.id,
            "candidate_id": terminal.step.id,
            "step_type": context.step.step_type,
            "step_status": terminal.step.status,
            "chapter_id": expected_chapter.chapter_id,
            "chapter_number": expected_chapter.chapter_number,
            "word_count": word_count,
            "quality_decision": NovelAutopilotQualityDecision::ManualReview,
            "quality_gate_action": quality_gate_action,
            "quality_diagnostics": quality_diagnostics,
            "result_digest": terminal.step.result_digest,
        }),
    })
}

async fn commit_accepted_repair(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    expected_chapter: ChapterBusinessSnapshot,
    generated: ChapterRepairCandidate,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    let word_count = generated.word_count;
    let result_digest = generated.content_digest.clone();
    let quality_metrics = generated.quality_metrics.clone();
    let committed = match NovelAutopilotRepository::commit_chapter_repair_step(
        context.db,
        &claimed.step.id,
        &context.record.user_id,
        claimed.run.version,
        claimed.run.epoch,
        &context.step.step_key,
        Some(&context.record.task_id),
        &expected_chapter,
        NovelAutopilotChapterRepairCommit {
            content: generated.content,
            word_count,
            status: generated.chapter_status,
            result_digest,
            quality_metrics,
        },
    )
    .await
    {
        Ok(committed) => committed,
        Err(NovelAutopilotRepositoryError::BusinessDataChanged) => {
            return finish_failure(
                context,
                claimed,
                ChapterRepairFailureInput::manual_review_context(
                    CHAPTER_REPAIR_BUSINESS_DATA_CHANGED,
                    NovelAutopilotFailureDiagnostic::context_invalid("business_data_changed"),
                ),
            )
            .await;
        }
        Err(error) => return Err(ChapterRepairAdapterError::Repository(error)),
    };

    Ok(ChapterRepairAdapterOutcome::StepCompleted {
        result: json!({
            "run_id": committed.run.id,
            "run_status": committed.run.status,
            "run_epoch": committed.run.epoch,
            "run_version": committed.run.version,
            "dispatch_status": "step_completed",
            "step_id": committed.step.id,
            "step_type": context.step.step_type,
            "step_status": committed.step.status,
            "chapter_id": expected_chapter.chapter_id,
            "chapter_number": expected_chapter.chapter_number,
            "word_count": word_count,
            "quality_decision": NovelAutopilotQualityDecision::Accept,
            "result_digest": committed.step.result_digest,
        }),
        run: Box::new(committed.run),
    })
}

async fn finish_provider_failure(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    config: &NovelAutopilotRunConfig,
    reason_code: &str,
    failure_diagnostic: Option<NovelAutopilotFailureDiagnostic>,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    let counts_as_provider_failure = failure_diagnostic
        .as_ref()
        .is_none_or(NovelAutopilotFailureDiagnostic::counts_as_provider_failure);
    let retryable = failure_diagnostic
        .as_ref()
        .is_none_or(|diagnostic| diagnostic.retryable);
    let next_failures = claimed.run.consecutive_provider_failures.saturating_add(1);
    let waiting_human = !retryable
        || claimed.step.attempt >= i32_from_u32(config.max_step_attempts)
        || (counts_as_provider_failure
            && next_failures >= i32_from_u32(config.max_consecutive_provider_failures));
    finish_failure(
        context,
        claimed,
        ChapterRepairFailureInput {
            reason_code,
            failure_counter_kind: if counts_as_provider_failure {
                NovelAutopilotFailureCounterKind::Provider
            } else {
                NovelAutopilotFailureCounterKind::None
            },
            waiting_human,
            quality_decision: None,
            candidate_evidence: None,
            failure_diagnostic,
        },
    )
    .await
}

async fn finish_quality_failure(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    config: &NovelAutopilotRunConfig,
    expected_chapter: &ChapterBusinessSnapshot,
    generated: ChapterRepairCandidate,
    decision: NovelAutopilotQualityDecision,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    let next_failures = claimed.run.consecutive_quality_failures.saturating_add(1);
    let waiting_human = quality_retry_budget_exhausted(
        claimed.step.attempt,
        next_failures,
        config.max_step_attempts,
        config.max_consecutive_quality_failures,
    );
    let reason_code = match decision {
        NovelAutopilotQualityDecision::AutoRepair => CHAPTER_REPAIR_QUALITY_AUTO_REPAIR,
        _ => CHAPTER_REPAIR_QUALITY_RETRY,
    };
    let persisted_decision = if waiting_human {
        NovelAutopilotQualityDecision::ManualReview
    } else {
        decision
    };
    if waiting_human {
        return persist_manual_review_candidate(context, claimed, expected_chapter, generated)
            .await;
    }
    let draft_attempt = generated.build_retry_draft_attempt(
        &expected_chapter.project_id,
        &claimed.step.id,
        &claimed.run.id,
        claimed.run.epoch,
        claimed.step.attempt,
        persisted_decision.as_str(),
    );
    let result_digest = generated.content_digest.clone();
    finish_failure(
        context,
        claimed,
        ChapterRepairFailureInput {
            reason_code,
            failure_counter_kind: NovelAutopilotFailureCounterKind::Quality,
            waiting_human: false,
            quality_decision: Some(persisted_decision),
            candidate_evidence: Some(NovelAutopilotChapterRepairFailureEvidence {
                expected_chapter: expected_chapter.clone(),
                draft_attempt,
                result_digest,
            }),
            failure_diagnostic: None,
        },
    )
    .await
}

async fn finish_failure(
    context: ChapterRepairStepContext<'_>,
    claimed: ClaimedNovelAutopilotStep,
    failure: ChapterRepairFailureInput<'_>,
) -> Result<ChapterRepairAdapterOutcome, ChapterRepairAdapterError> {
    let ChapterRepairFailureInput {
        reason_code,
        failure_counter_kind,
        waiting_human,
        quality_decision,
        candidate_evidence,
        failure_diagnostic,
    } = failure;
    let quality_diagnostics = candidate_evidence.as_ref().map(|evidence| {
        build_safe_quality_diagnostic(
            evidence.draft_attempt.quality_metrics.as_ref(),
            evidence.draft_attempt.quality_gate_action.as_deref(),
            Some(&evidence.result_digest),
        )
    });
    let retry_after_seconds = failure_diagnostic
        .as_ref()
        .and_then(NovelAutopilotFailureDiagnostic::retry_after_seconds);
    let terminal = NovelAutopilotRepository::finish_chapter_repair_failure(
        context.db,
        &claimed.step.id,
        &context.record.user_id,
        claimed.run.version,
        claimed.run.epoch,
        &context.step.step_key,
        Some(&context.record.task_id),
        reason_code,
        failure_counter_kind,
        retry_after_seconds,
        waiting_human,
        quality_decision,
        candidate_evidence,
    )
    .await
    .map_err(ChapterRepairAdapterError::Repository)?;

    let mut result = json!({
        "run_id": terminal.run.id,
        "run_status": terminal.run.status,
        "run_epoch": terminal.run.epoch,
        "run_version": terminal.run.version,
        "dispatch_status": if waiting_human { "waiting_human" } else { "retry_scheduled" },
        "reason_code": reason_code,
        "step_id": terminal.step.id,
        "step_type": context.step.step_type,
        "step_status": terminal.step.status,
        "chapter_id": context.step.chapter_id,
        "chapter_number": context.step.chapter_number,
        "attempt": terminal.step.attempt,
        "quality_decision": terminal.step.quality_decision,
        "result_digest": terminal.step.result_digest,
    });
    if let Some(quality_diagnostics) = quality_diagnostics {
        result["quality_diagnostics"] = quality_diagnostics;
    }
    if let Some(failure_diagnostic) = failure_diagnostic {
        result["failure_diagnostic"] = failure_diagnostic.to_value();
    }
    if waiting_human {
        Ok(ChapterRepairAdapterOutcome::WaitingHuman { result })
    } else {
        Ok(ChapterRepairAdapterOutcome::StepCompleted {
            result,
            run: Box::new(terminal.run),
        })
    }
}

fn route_quality_action(action: Option<&str>) -> ChapterRepairQualityRoute {
    match action.map(str::trim).filter(|action| !action.is_empty()) {
        None | Some("continue" | "allow_save" | "accept" | "pass" | "passed") => {
            ChapterRepairQualityRoute::Accept
        }
        Some("auto_repair" | "repair") => {
            ChapterRepairQualityRoute::Retry(NovelAutopilotQualityDecision::AutoRepair)
        }
        Some("retry") => ChapterRepairQualityRoute::Retry(NovelAutopilotQualityDecision::Retry),
        Some("manual_review" | "reject") | Some(_) => ChapterRepairQualityRoute::ManualReview,
    }
}

fn ensure_not_cancelled(
    cancellation_token: &CooperativeCancellationToken,
) -> Result<(), ChapterRepairAdapterError> {
    if cancellation_token.is_cancelled() {
        Err(ChapterRepairAdapterError::Cancelled)
    } else {
        Ok(())
    }
}

fn i32_from_u32(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn quality_retry_budget_exhausted(
    attempt: i32,
    next_quality_failures: i32,
    max_step_attempts: u32,
    max_consecutive_quality_failures: u32,
) -> bool {
    attempt >= i32_from_u32(max_step_attempts)
        || next_quality_failures >= i32_from_u32(max_consecutive_quality_failures)
}

#[cfg(test)]
mod tests {
    use super::{quality_retry_budget_exhausted, route_quality_action, ChapterRepairQualityRoute};
    use crate::services::novel_autopilot::types::NovelAutopilotQualityDecision;

    #[test]
    fn repair_quality_actions_are_exhaustive_and_conservative() {
        assert_eq!(
            route_quality_action(None),
            ChapterRepairQualityRoute::Accept
        );
        assert_eq!(
            route_quality_action(Some("continue")),
            ChapterRepairQualityRoute::Accept
        );
        assert_eq!(
            route_quality_action(Some("allow_save")),
            ChapterRepairQualityRoute::Accept
        );
        assert_eq!(
            route_quality_action(Some("auto_repair")),
            ChapterRepairQualityRoute::Retry(NovelAutopilotQualityDecision::AutoRepair)
        );
        assert_eq!(
            route_quality_action(Some("retry")),
            ChapterRepairQualityRoute::Retry(NovelAutopilotQualityDecision::Retry)
        );
        assert_eq!(
            route_quality_action(Some("reject")),
            ChapterRepairQualityRoute::ManualReview
        );
        assert_eq!(
            route_quality_action(Some("unknown")),
            ChapterRepairQualityRoute::ManualReview
        );
    }

    #[test]
    fn third_quality_failure_exhausts_budget_without_scheduling_a_fourth_retry() {
        assert!(!quality_retry_budget_exhausted(1, 1, 3, 3));
        assert!(!quality_retry_budget_exhausted(2, 2, 3, 3));
        assert!(quality_retry_budget_exhausted(3, 3, 3, 3));
        assert!(quality_retry_budget_exhausted(2, 3, 5, 3));
    }
}
