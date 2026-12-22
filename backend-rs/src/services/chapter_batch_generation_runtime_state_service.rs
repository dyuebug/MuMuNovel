use serde_json::{json, Value};
pub(crate) mod attempt_input_owner;
pub(crate) mod chapter_commit;
pub(crate) mod follow_up_analysis_owner;
pub(crate) mod quality_payload_owner;
pub(crate) mod resume_restore_owner;
pub(crate) mod resume_semantics_owner;
pub(crate) mod retry_routing_owner;
pub(crate) mod runtime_checkpoint_owner;
pub(crate) mod runtime_driver_owner;
pub(crate) mod runtime_launch_owner;
pub(crate) mod runtime_persistence_owner;
pub(crate) mod runtime_snapshot_owner;
pub(crate) mod selected_candidate_event_owner;
pub(crate) mod startup_and_command_projection_owner;
pub(crate) mod terminal_runtime_patch_owner;
pub(crate) mod terminal_semantics_owner;

pub(crate) use self::attempt_input_owner::{
    build_batch_generation_attempt_input_owner_contract, BatchGenerationAttemptInputPlan,
};
#[cfg(test)]
pub(crate) use self::follow_up_analysis_owner::{
    build_batch_generation_analysis_completed_snapshot, format_analysis_error_message,
    BatchGenerationAnalysisAttemptPlan, BatchGenerationAnalysisAttemptResolution,
    BatchGenerationAnalysisCompletionPersistencePlan, BatchGenerationAnalysisRoutingPlan,
    BatchGenerationAnalysisStartedPersistencePlan,
};
pub(crate) use self::follow_up_analysis_owner::{
    build_batch_generation_follow_up_analysis_owner_contract, BatchGenerationFollowUpAnalysisPlan,
};
pub(crate) use self::quality_payload_owner::{
    build_batch_generation_quality_payload_owner_contract,
    build_batch_generation_runtime_state_payload_from_current_quality,
    build_batch_generation_runtime_state_payload_preserving_quality_state,
    build_current_chapter_latest_quality_metrics_from_plot_analysis,
    build_current_chapter_quality_summary_from_plot_analysis,
};
#[cfg(test)]
pub(crate) use self::resume_restore_owner::build_batch_generation_resume_runtime_checkpoint;
pub(crate) use self::resume_restore_owner::restore_batch_generation_runtime_compat_options_from_persisted_runtime_context;
pub(crate) use self::resume_restore_owner::{
    build_batch_generation_resume_restore_owner_contract,
    prepare_batch_generation_resume_restored_runtime_state, BatchGenerationPersistedRuntimeContext,
    PrepareBatchGenerationResumeRuntimeStateError, PreparedBatchGenerationResumeRuntimeLaunch,
    PreparedSingleChapterResumeRuntimeLaunch, RestoredResumeRuntimeStateProjection,
};
pub(crate) use self::resume_semantics_owner::{
    build_batch_generation_resume_semantics_owner_contract, ResolveResumeExecutionSelectionError,
    ResumeBatchGenerationCommandState, ResumeExecutionSelection, ResumeResetSemantics,
};
#[cfg(test)]
pub(crate) use self::retry_routing_owner::{
    batch_generation_retry_backoff_seconds, build_batch_generation_failed_task_error_message,
    should_retry_batch_generation_attempt, BatchGenerationRetryPersistenceContract,
    BatchGenerationRetryPersistencePlan, BatchGenerationRetryProgressionPlan,
};
pub(crate) use self::retry_routing_owner::{
    build_batch_generation_retry_routing_owner_contract, BatchGenerationGenericFailureRoutingPlan,
    BatchGenerationQualityGateRoutingPlan, BatchGenerationStepFailureContext,
};
pub(crate) use self::runtime_checkpoint_owner::{
    build_batch_generation_runtime_checkpoint_for_stage,
    build_batch_generation_runtime_checkpoint_owner_contract, BatchGenerationFailureKind,
    BatchGenerationSnapshotStage,
};
#[cfg(test)]
pub(crate) use self::runtime_checkpoint_owner::{
    build_pending_batch_generation_runtime_checkpoint,
    checkpoint_message_for_batch_generation_failure, compute_batch_running_progress,
};
pub(crate) use self::runtime_driver_owner::{
    build_batch_generation_runtime_driver_owner_contract, BatchGenerationAttemptProgression,
    BatchGenerationRuntimeDriverProgression, BatchGenerationRuntimeLifecyclePlan,
    BatchGenerationStepProgress,
};
#[cfg(test)]
pub(crate) use self::runtime_driver_owner::{
    build_non_applied_generated_result_quality_runtime_state,
    BatchGenerationPostAnalysisTerminalOutcome, BatchGenerationPostAnalysisTerminalPlan,
    BatchGenerationPostWriteGuardOutcome, BatchGenerationPostWriteGuardPlan,
    PreparedBatchGenerationStepExecution,
};
pub(crate) use self::runtime_launch_owner::{
    build_batch_generation_execution_input,
    build_batch_generation_runtime_launch_input_from_runtime_state_seed,
    build_batch_generation_runtime_launch_owner_contract, dispatch_batch_generation_runtime,
    prepare_batch_generation_runtime_launch_input_from_request_runtime_state,
    BatchGenerationExecutionInput, BatchGenerationRuntimeSession,
};
#[cfg(test)]
pub(crate) use self::runtime_persistence_owner::{
    append_failed_chapter_entry, build_batch_generation_failed_chapter_entry,
    build_quality_gate_blocked_failed_chapter_entry,
    extract_quality_gate_failed_metrics_from_runtime_state, ModelFieldUpdate, TaskTimestampUpdate,
};
pub(crate) use self::runtime_persistence_owner::{
    build_batch_generation_runtime_persistence_owner_contract, BatchGenerationFailedChapterContext,
    BatchGenerationResumeTaskResetMutationPlan, BatchGenerationRuntimePersistencePlan,
    BatchGenerationTaskStage, BatchGenerationTaskStageMutation,
};
pub(crate) use self::runtime_snapshot_owner::{
    build_batch_generation_runtime_snapshot_owner_contract, merge_batch_generation_runtime_state,
    persist_batch_generation_runtime_plan, persist_batch_generation_runtime_snapshot_replace,
    project_merged_batch_generation_runtime_state, upsert_batch_generation_runtime_snapshot,
};
pub(crate) use self::selected_candidate_event_owner::{
    build_batch_generation_selected_candidate_event_owner_contract,
    build_batch_generation_selected_candidate_event_snapshot,
};
#[cfg(test)]
pub(crate) use self::startup_and_command_projection_owner::PrepareBatchGenerationCancelPersistenceError;
pub(crate) use self::startup_and_command_projection_owner::{
    build_batch_generation_startup_and_command_projection_owner_contract,
    build_batch_generation_startup_snapshot_and_runtime_launch_input_from_runtime_state_seed,
    cancel_owned_batch_generation_runtime_command, reset_batch_generation_task_for_resume,
    BatchGenerationQueuedCreateResponseChapter, BatchGenerationQueuedSnapshotPlan,
    BatchGenerationResumeResetPersistencePlan, CancelBatchGenerationTaskCommandError,
};
#[cfg(test)]
pub(crate) use self::startup_and_command_projection_owner::{
    prepare_batch_generation_cancel_persistence_plan, BatchGenerationCancelledPersistencePlan,
    BatchGenerationResumeSnapshotPlan,
};
#[cfg(test)]
pub(crate) use self::terminal_runtime_patch_owner::build_quality_gate_blocked_runtime_state_patch_from_workflow_state;
pub(crate) use self::terminal_runtime_patch_owner::{
    apply_manual_review_terminal_fields, build_generation_terminal_runtime_patch_owner_contract,
    build_retry_quality_runtime_patch_contract_from_workflow_state,
};
pub(crate) use self::terminal_semantics_owner::{
    build_batch_generation_terminal_semantics_owner_contract,
    resolve_batch_generation_quality_gate_terminal_semantics,
};

use crate::services::chapter_batch_generation_task_payload_base_service::{
    estimated_task_minutes, BatchGenerationQualityStatusContext,
};
use crate::services::chapter_generation_execution_contract_service::{
    build_batch_request_runtime_state_owner_contract, PreparedGenerationExecutionConfig,
};
use crate::services::chapter_generation_runtime_service::quality_runtime_context_owner::build_generation_quality_runtime_owner_contract;
use crate::services::chapter_generation_runtime_service::snapshot_persistence_owner::{
    build_chapter_generation_snapshot_owner_contract, load_chapter_generation_snapshot,
};
use crate::services::chapter_single_generation_runtime_seed_service::prepare_single_chapter_runtime_launch_input_from_request_runtime_state;
pub(crate) fn build_batch_generation_runtime_state_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_runtime_state_service",
        "scope": "batch_generation_runtime_lifecycle_execution_input_checkpoint_candidate_events_retry_terminal_and_follow_up_analysis",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapter_batch_generation_runtime_state_service.rs",
            "backend-rs/src/services/chapter_generation_runtime_service/story_repair_quality_context_owner.rs",
            "backend-rs/src/services/chapter_batch_generation_resume_task_command_service.rs",
            "backend-rs/src/services/chapter_batch_generation_read_context_service.rs",
            "backend-rs/src/services/chapter_generation_runtime_service.rs",
            "backend-rs/src/services/chapter_generation_runtime_service/snapshot_persistence_owner.rs",
            "backend-rs/src/api/health.rs"
        ],
        "behavior_contract": {
            "runtime_entrypoints": [
                "build_batch_generation_execution_input",
                "BatchGenerationRuntimeLifecyclePlan::from_execution_input",
                "BatchGenerationRuntimeLifecyclePlan::start",
                "PreparedBatchGenerationStepExecution::start"
            ],
            "response_payload_entrypoints": [
                "CancelledBatchGenerationStatusProjection::build_status_payload_for_task",
                "build_batch_generation_status_task_payload_with_quality_context",
                "BatchGenerationQueuedSnapshotPlan::into_create_response_payload",
                "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload",
                "BatchGenerationCancelledPersistencePlan::build_response_payload_for_task"
            ],
            "cancel_prepare_entrypoints": [
                "prepare_batch_generation_cancel_persistence_plan",
                "BatchGenerationCancelledPersistencePlan::from_sources"
            ],
            "cancel_command_entrypoints": [
                "cancel_owned_batch_generation_runtime_command",
                "BatchGenerationCancelledPersistencePlan::persist"
            ],
            "resume_restore_entrypoints": [
                "prepare_batch_generation_resume_restored_runtime_state",
                "BatchGenerationPersistedRuntimeContext::from_snapshot",
                "RestoredResumeRuntimeStateProjection::from_persisted_runtime_context"
            ],
            "candidate_gateway_entrypoints": [
                "generate_and_persist_batch_chapter_content_with_candidate_route_gateway",
                "build_batch_generation_selected_candidate_event_snapshot",
                "build_batch_generation_selected_candidate_event_batch"
            ],
            "checkpoint_entrypoints": [
                "build_pending_batch_generation_runtime_checkpoint",
                "BatchGenerationSnapshotStage::build_checkpoint",
                "BatchGenerationRuntimePersistencePlan::persist"
            ],
            "retry_and_terminal_entrypoints": [
                "BatchGenerationRetryPersistencePlan",
                "BatchGenerationRetryProgressionPlan::execute",
                "BatchGenerationQualityGateRoutingPlan",
                "BatchGenerationPostAnalysisTerminalPlan",
                "resolve_batch_generation_quality_gate_terminal_semantics",
                "resolve_failed_terminal_semantics_from_sources"
            ],
            "follow_up_analysis_entrypoints": [
                "BatchGenerationFollowUpAnalysisPlan::from_generated_result",
                "prepare_chapter_analysis_execution",
                "analyze_generated_chapter_follow_up"
            ],
            "runtime_state_keys": [
                "progress",
                "checkpoint",
                "candidate_gateway",
                "selected_candidate_events",
                "quality_metrics_summary_state",
                "active_story_repair_payload"
            ],
            "gateway_config": [
                "ChapterCandidateRouteGatewayConfig",
                "batch create/resume routes pass route/AppConfig supplied gateway config into runtime launch"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_write_workflow_service",
            "chapter_batch_generation_resume_task_command_service",
            "chapter_batch_generation_read_context_service",
            "chapter-batch-generation-active-gateway-smoke-rust",
            "chapter_batch_generation"
        ],
        "selected_candidate_event_owner_contract": build_batch_generation_selected_candidate_event_owner_contract(),
        "terminal_runtime_patch_owner_contract": build_generation_terminal_runtime_patch_owner_contract(),
        "resume_restore_owner_contract": build_batch_generation_resume_restore_owner_contract(),
        "follow_up_analysis_owner_contract": build_batch_generation_follow_up_analysis_owner_contract(),
        "retry_routing_owner_contract": build_batch_generation_retry_routing_owner_contract(),
        "startup_and_command_projection_owner_contract": build_batch_generation_startup_and_command_projection_owner_contract(),
        "runtime_driver_owner_contract": build_batch_generation_runtime_driver_owner_contract(),
        "attempt_input_owner_contract": build_batch_generation_attempt_input_owner_contract(),
        "runtime_persistence_owner_contract": build_batch_generation_runtime_persistence_owner_contract(),
        "quality_payload_owner_contract": build_batch_generation_quality_payload_owner_contract(),
        "runtime_checkpoint_owner_contract": build_batch_generation_runtime_checkpoint_owner_contract(),
        "resume_semantics_owner_contract": build_batch_generation_resume_semantics_owner_contract(),
        "runtime_launch_owner_contract": build_batch_generation_runtime_launch_owner_contract(),
        "runtime_snapshot_owner_contract": build_batch_generation_runtime_snapshot_owner_contract(),
        "terminal_semantics_owner_contract": build_batch_generation_terminal_semantics_owner_contract(),
        "snapshot_persistence_owner_contract": build_chapter_generation_snapshot_owner_contract(),
        "service_runtime_closeout_status": {
            "owner_profile": "phase5-batch-generation-owner",
            "batch_generation_manifest_probe_count": 11,
            "rust_manifest_probe_count": 11,
            "python_fallback_probe_count": 0,
            "runtime_lifecycle_owner": "BatchGenerationRuntimeLifecyclePlan::start",
            "step_execution_owner": "PreparedBatchGenerationStepExecution::start",
            "candidate_gateway_owner": "generate_and_persist_batch_chapter_content_with_candidate_route_gateway",
            "selected_candidate_event_owner": "build_batch_generation_selected_candidate_event_batch",
            "checkpoint_owner": "BatchGenerationRuntimePersistencePlan::persist",
            "retry_progression_owner": "BatchGenerationRetryProgressionPlan::execute",
            "terminal_runtime_owner": "BatchGenerationPostAnalysisTerminalPlan",
            "follow_up_analysis_owner": "BatchGenerationFollowUpAnalysisPlan::from_generated_result",
            "create_response_payload_owner": "BatchGenerationQueuedSnapshotPlan::into_create_response_payload",
            "resume_response_payload_owner": "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload",
            "cancel_response_payload_owner": "BatchGenerationCancelledPersistencePlan::build_response_payload_for_task",
            "cancel_prepare_owner": "prepare_batch_generation_cancel_persistence_plan",
            "cancel_task_command_owner": "cancel_owned_batch_generation_runtime_command",
            "resume_restore_owner": "prepare_batch_generation_resume_restored_runtime_state",
            "gateway_config_owner": "ChapterCandidateRouteGatewayConfig",
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "batch-generation read-context source-map package deleted; surviving Python closeout work is now limited to separate shared runtime/projection source-map packages",
            "status": "rust_batch_generation_runtime_state_owner_with_deleted_route_package_source_map"
        },
        "validation_boundary": [
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test api::health",
            "python backend/tools/run_strangler_gateway_smoke.py --validate-manifest-only",
            "cargo check"
        ],
        "rollback_boundary": {
            "runtime_knob": "python_candidate_executor_fallback",
            "source_map_policy": "batch_generation_route_package_source_map_deleted_surviving_python_closeout_moves_to_read_context_and_shared_projection_packages",
            "python_fallback_removal_ready": true,
            "rollback_files": []
        }
    })
}

#[cfg(test)]
mod tests;
