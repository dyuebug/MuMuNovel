use super::chapter_commit::AnalysisAttemptKey;
use super::follow_up_analysis_owner::AnalysisStart;
use super::retry_routing_owner::RetryCause;
use super::{
    batch_generation_retry_backoff_seconds, build_batch_generation_attempt_input_owner_contract,
    build_batch_generation_execution_input, build_batch_generation_quality_payload_owner_contract,
    build_batch_generation_resume_runtime_checkpoint,
    build_batch_generation_runtime_checkpoint_for_stage,
    build_batch_generation_runtime_launch_input_from_runtime_state_seed,
    build_batch_generation_runtime_persistence_owner_contract,
    build_batch_generation_runtime_state_owner_contract,
    build_batch_generation_selected_candidate_event_owner_contract,
    build_pending_batch_generation_runtime_checkpoint,
    build_quality_gate_blocked_runtime_state_patch_from_workflow_state,
    build_retry_quality_runtime_patch_contract_from_workflow_state,
    checkpoint_message_for_batch_generation_failure, compute_batch_running_progress,
    dispatch_batch_generation_runtime, merge_batch_generation_runtime_state,
    prepare_batch_generation_cancel_persistence_plan,
    prepare_batch_generation_resume_restored_runtime_state,
    restore_batch_generation_runtime_compat_options_from_persisted_runtime_context,
    should_retry_batch_generation_attempt, BatchGenerationAnalysisAttemptPlan,
    BatchGenerationAttemptInputPlan, BatchGenerationAttemptProgression,
    BatchGenerationExecutionInput, BatchGenerationFailureKind, BatchGenerationFollowUpAnalysisPlan,
    BatchGenerationPersistedRuntimeContext, BatchGenerationPostAnalysisTerminalOutcome,
    BatchGenerationPostAnalysisTerminalPlan, BatchGenerationPostWriteGuardOutcome,
    BatchGenerationPostWriteGuardPlan, BatchGenerationQueuedSnapshotPlan,
    BatchGenerationResumeSnapshotPlan, BatchGenerationRetryProgressionPlan,
    BatchGenerationRuntimeDriverProgression, BatchGenerationRuntimeLifecyclePlan,
    BatchGenerationRuntimeSession, BatchGenerationSnapshotStage, BatchGenerationStepProgress,
    BatchGenerationTaskStage, ModelFieldUpdate, PrepareBatchGenerationCancelPersistenceError,
    PrepareBatchGenerationResumeRuntimeStateError, PreparedBatchGenerationStepExecution,
    ResumeBatchGenerationCommandState, ResumeResetSemantics, TaskTimestampUpdate,
};
use crate::ai::AIConfig;
use crate::models::{batch_generation_snapshot, batch_generation_task, chapter};
use crate::services::chapters::batch_generation::read_context::task_recovery_owner::observe_running_analysis_page;
use crate::services::chapters::batch_generation::runtime_state::terminal_runtime_patch_owner::{
    apply_terminal_quality_runtime_patch_contract,
    build_manual_review_terminal_runtime_patch_contract,
};
use crate::services::chapters::batch_generation::task_payload_base::{
    BatchGenerationFailedTerminalKind, BatchGenerationFailedTerminalSemantics,
};
use crate::services::chapters::batch_generation::write_workflow::build_batch_generation_runtime_state_payload_from_parts_with_explicit_payload;
use crate::services::chapters::candidate::route_gateway::ChapterCandidateRouteGatewayConfig;
use crate::services::chapters::generation::execution_contract::{
    build_prompt_overrides_from_compat_options, SingleChapterGenerationCompatOptions,
};
use crate::services::chapters::generation::execution_contract::{
    BatchGenerationRequestRuntimeState, PreparedGenerationExecutionConfig,
    PreparedRoleModelPolicyContext,
};
use crate::services::chapters::generation::runtime::quality_runtime_context_owner::{
    normalize_terminal_quality_history as shared_normalize_terminal_quality_history,
    normalize_terminal_quality_history_context as shared_normalize_terminal_quality_history_context,
};
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::generation::GenerationAttempt;
use crate::services::generation::contract::{
    build_generation_contract_snapshot, merge_generation_contract_runtime_snapshot,
    read_generation_contract_runtime_snapshot, GenerationContractSnapshotRead,
    GenerationIntentKind, GenerationIntentV1, GenerationTarget, StoryPacketV1,
};
use crate::services::generation::role_model_policy::{
    resolve_role_model_policy, GenerationRole, RoleModelPolicyV1, RoleModelResolutionInput,
};
use crate::services::workflows::cooperative_cancellation::{
    global_cooperative_cancellation_registry, CooperativeCancellationScope,
};
use chrono::NaiveDate;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, Database, DatabaseConnection, EntityTrait,
    QueryFilter, Schema, Set, TransactionTrait,
};
use serde_json::{json, Value};

#[test]
fn should_publish_batch_generation_runtime_state_owner_contract() {
    let contract = build_batch_generation_runtime_state_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service"
    );
    assert!(contract["python_source_map"]
        .as_array()
        .expect("python source map")
        .is_empty());
    assert_eq!(
        contract["rust_owner_map"][0],
        "backend-rs/src/services/chapters/batch_generation/runtime_state.rs"
    );
    assert_eq!(
        contract["rust_owner_map"][1],
        "backend-rs/src/services/chapters/generation/runtime/story_repair_quality_context_owner.rs"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_entrypoints"][0],
        "build_batch_generation_execution_input"
    );
    assert_eq!(
        contract["behavior_contract"]["candidate_gateway_entrypoints"][1],
        "build_batch_generation_selected_candidate_event_snapshot"
    );
    assert_eq!(
        contract["behavior_contract"]["response_payload_entrypoints"][0],
        "CancelledBatchGenerationStatusProjection::build_status_payload_for_task"
    );
    assert_eq!(
        contract["behavior_contract"]["response_payload_entrypoints"][1],
        "build_batch_generation_status_task_payload_with_quality_context"
    );
    assert_eq!(
        contract["behavior_contract"]["response_payload_entrypoints"][2],
        "BatchGenerationQueuedSnapshotPlan::into_create_response_payload"
    );
    assert_eq!(
        contract["behavior_contract"]["response_payload_entrypoints"][3],
        "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload"
    );
    assert_eq!(
        contract["behavior_contract"]["cancel_prepare_entrypoints"][0],
        "prepare_batch_generation_cancel_persistence_plan"
    );
    assert_eq!(
        contract["behavior_contract"]["cancel_command_entrypoints"][0],
        "cancel_owned_batch_generation_runtime_command"
    );
    assert_eq!(
        contract["behavior_contract"]["resume_restore_entrypoints"][0],
        "prepare_batch_generation_resume_restored_runtime_state"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["create_response_payload_owner"],
        "BatchGenerationQueuedSnapshotPlan::into_create_response_payload"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["resume_response_payload_owner"],
        "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["cancel_prepare_owner"],
        "prepare_batch_generation_cancel_persistence_plan"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["cancel_task_command_owner"],
        "cancel_owned_batch_generation_runtime_command"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["resume_restore_owner"],
        "prepare_batch_generation_resume_restored_runtime_state"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["cancel_response_payload_owner"],
        "BatchGenerationCancelledPersistencePlan::build_response_payload_for_task"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["behavior_contract"]["write_functions"][0],
        "persist_chapter_generation_runtime_snapshot"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_and_terminal_entrypoints"][3],
        "BatchGenerationPostAnalysisTerminalPlan"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_and_terminal_entrypoints"][4],
        "resolve_batch_generation_quality_gate_terminal_semantics"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_and_terminal_entrypoints"][5],
        "resolve_failed_terminal_semantics_from_sources"
    );
    assert_eq!(
        contract["behavior_contract"]["follow_up_analysis_entrypoints"][2],
        "analyze_generated_chapter_follow_up"
    );
    assert_eq!(
        contract["active_consumers"][3],
        "chapter-batch-generation-active-gateway-smoke-rust"
    );
    assert_eq!(contract["active_consumers"][4], "chapter_batch_generation");
    assert_eq!(
        contract["selected_candidate_event_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::selected_candidate_event_owner"
    );
    assert_eq!(
        contract["terminal_runtime_patch_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::terminal_runtime_patch"
    );
    assert_eq!(
        contract["runtime_persistence_owner_contract"]["python_source_map"]
            .as_array()
            .expect("runtime persistence python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["resume_restore_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::resume_restore_runtime_projection"
    );
    assert_eq!(
        contract["follow_up_analysis_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::follow_up_analysis_runtime_projection"
    );
    assert_eq!(
        contract["retry_routing_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::retry_failure_quality_gate_routing"
    );
    assert_eq!(
        contract["retry_routing_owner_contract"]["python_source_map"]
            .as_array()
            .expect("retry routing python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["startup_and_command_projection_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::startup_cancel_resume_task_payload_projection"
    );
    assert_eq!(
        contract["startup_and_command_projection_owner_contract"]["python_source_map"]
            .as_array()
            .expect("startup and command python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["runtime_driver_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_driver_execution_chain"
    );
    assert_eq!(
        contract["attempt_input_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::attempt_input_prompt_provider_gateway_execution"
    );
    assert_eq!(
        contract["runtime_persistence_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_persistence_task_mutation_projection"
    );
    assert_eq!(
        contract["runtime_launch_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_launch_session_dispatch"
    );
    assert_eq!(
        contract["runtime_snapshot_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_snapshot_merge_write_projection"
    );
    assert_eq!(
        contract["resume_semantics_owner_contract"]["python_source_map"]
            .as_array()
            .expect("resume semantics python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["resume_semantics_owner_contract"]["rollback_boundary"]["source_map_policy"],
        "batch_generation_resume_semantics_owner_is_rust_only_and_surviving_resume_route_surfaces_are_tracked_by_external_command_contracts"
    );
    assert_eq!(
        contract["runtime_launch_owner_contract"]["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_launch_owner_is_rust_only_and_surviving_launch_dispatch_surfaces_are_tracked_by_external_runtime_contracts"
    );
    assert_eq!(
        contract["runtime_checkpoint_owner_contract"]["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_checkpoint_owner_is_rust_only_and_surviving_checkpoint_projection_surfaces_are_tracked_by_external_runtime_contracts"
    );
    assert_eq!(
        contract["terminal_semantics_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::quality_gate_terminal_semantics_projection"
    );
    assert_eq!(
        contract["quality_payload_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::quality_payload_current_quality_projection"
    );
    assert_eq!(
        contract["rollback_boundary"]["python_fallback_removal_ready"],
        true
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["owner_profile"],
        "phase5-batch-generation-owner"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["batch_generation_manifest_probe_count"],
        11
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["rust_manifest_probe_count"],
        11
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["python_fallback_probe_count"],
        0
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["runtime_lifecycle_owner"],
        "BatchGenerationRuntimeLifecyclePlan::start"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["candidate_gateway_owner"],
        "generate_and_persist_batch_chapter_content_with_candidate_route_gateway"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["selected_candidate_event_owner"],
        "build_batch_generation_selected_candidate_event_batch"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["remaining_cutover_gate"],
        "batch-generation read-context source-map package deleted; surviving Python closeout work is now limited to separate shared runtime/projection source-map packages"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_route_package_source_map_deleted_surviving_python_closeout_moves_to_read_context_and_shared_projection_packages"
    );
    assert!(contract["rollback_boundary"]["rollback_files"]
        .as_array()
        .expect("rollback files")
        .is_empty());
    assert_eq!(
        contract["service_runtime_closeout_status"]["status"],
        "rust_batch_generation_runtime_state_owner_with_deleted_route_package_source_map"
    );
}

#[test]
fn should_publish_selected_candidate_event_owner_contract() {
    let contract = build_batch_generation_selected_candidate_event_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::selected_candidate_event_owner"
    );
    assert_eq!(
        contract["behavior_contract"]["entrypoints"][0],
        "build_batch_generation_selected_candidate_event_snapshot"
    );
    assert_eq!(
        contract["behavior_contract"]["entrypoints"][1],
        "build_batch_generation_selected_candidate_event_batch"
    );
    assert_eq!(
        contract["behavior_contract"]["projection_helpers"][0],
        "snapshot_chapter_candidate_event_view"
    );
    assert_eq!(
        contract["behavior_contract"]["projection_helpers"][3],
        "quality_gate_plan_allows_selected_candidate_chunks"
    );
    assert!(contract
        .as_object()
        .and_then(|item| item.get("terminal_runtime_patch_owner_contract"))
        .is_none());
    assert_eq!(
        contract["active_consumers"][1],
        "chapter-batch-generation-active-gateway-smoke-rust"
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        contract["service_runtime_closeout_status"]["status"],
        "rust_batch_generation_selected_candidate_event_owner_source_map_deleted"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_selected_candidate_event_owner_is_rust_only_and_surviving_python_runtime_surfaces_are_tracked_by_external_runtime_state_contracts"
    );
}

#[test]
fn should_publish_terminal_runtime_patch_owner_contract() {
    let contract = super::build_generation_terminal_runtime_patch_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::terminal_runtime_patch"
    );
    assert_eq!(
        contract["behavior_contract"]["patch_entrypoints"][0],
        "build_quality_gate_blocked_runtime_state_patch"
    );
    assert_eq!(
        contract["behavior_contract"]["patch_entrypoints"][3],
        "build_retry_quality_runtime_patch_contract_from_workflow_state"
    );
    assert_eq!(
        contract["behavior_contract"]["patch_helpers"][0],
        "infer_quality_scope_from_workflow_runtime_state"
    );
    assert_eq!(
        contract["behavior_contract"]["patch_helpers"][5],
        "insert_retry_active_story_repair_payload"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["owner"],
        "chapter_generation_runtime_service::quality_runtime_context_owner"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["behavior_contract"]["quality_fields"],
        json!([
            "latest_quality_metrics",
            "quality_metrics_history",
            "quality_metrics_summary_state",
            "quality_metrics_summary",
            "quality_history_context"
        ])
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["owner"],
        "chapter_generation_execution_contract_service::request_runtime_state"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["behavior_contract"]["entrypoints"][3],
        "parse_batch_generation_request_runtime_state"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("terminal runtime patch python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["active_consumers"][2],
        "chapter-batch-generation-active-gateway-smoke-rust"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_terminal_runtime_patch_owner_is_rust_only_and_surviving_story_repair_task_runtime_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_resume_restore_owner_contract() {
    let contract = super::build_batch_generation_resume_restore_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::resume_restore_runtime_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["restore_entrypoints"][0],
        "prepare_batch_generation_resume_restored_runtime_state"
    );
    assert_eq!(
        contract["behavior_contract"]["restore_entrypoints"][3],
        "BatchGenerationPersistedRuntimeContext::build_restored_resume_runtime_state"
    );
    assert_eq!(
        contract["behavior_contract"]["compat_and_quality_restore_helpers"][0],
        "BatchGenerationPersistedRuntimeContext::restored_resume_compat_options"
    );
    assert_eq!(
        contract["behavior_contract"]["compat_and_quality_restore_helpers"][3],
        "BatchGenerationPersistedRuntimeContext::restored_quality_runtime_context"
    );
    assert_eq!(
        contract["behavior_contract"]["launch_projection_entrypoints"][2],
        "RestoredResumeRuntimeStateProjection::into_launch_parts"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["owner"],
        "chapter_generation_runtime_service::quality_runtime_context_owner"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["rust_owner_map"][2],
        "resolve_generation_quality_runtime_context_from_persisted_sources"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["owner"],
        "chapter_generation_execution_contract_service::request_runtime_state"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["behavior_contract"]["entrypoints"][3],
        "parse_batch_generation_request_runtime_state"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["owner"],
        "chapter_generation_runtime_service::story_repair_quality_context_owner"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["behavior_contract"]
            ["resume_precedence"][0],
        "runtime_active_story_repair_payload"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["behavior_contract"]
            ["active_payload_fields"][0],
        "summary"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("resume restore python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["active_consumers"][0],
        "chapter_batch_generation_resume_task_command_service"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_resume_restore_owner_is_rust_only_and_surviving_story_repair_runtime_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_follow_up_analysis_owner_contract() {
    let contract = super::build_batch_generation_follow_up_analysis_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::follow_up_analysis_runtime_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["attempt_entrypoints"][0],
        "BatchGenerationFollowUpAnalysisPlan::from_generated_result"
    );
    assert_eq!(
        contract["behavior_contract"]["attempt_entrypoints"][4],
        "BatchGenerationAnalysisAttemptPlan::resolve_result"
    );
    assert_eq!(
        contract["behavior_contract"]["persistence_entrypoints"][3],
        "BatchGenerationAnalysisCompletionPersistencePlan::persist"
    );
    assert_eq!(
        contract["behavior_contract"]["routing_entrypoints"][2],
        "should_stop_batch_generation_analysis_without_retry"
    );
    assert_eq!(
        contract["behavior_contract"]["analysis_gateways"][1],
        "analyze_generated_chapter_follow_up"
    );
    assert_eq!(
        contract["analysis_runtime_owner_contract"]["owner"],
        "chapter_analysis_runtime_service"
    );
    assert_eq!(
        contract["analysis_runtime_owner_contract"]["behavior_contract"]["runtime_trigger_owner"],
        "trigger_runtime_owner::execute_prepared_chapter_analysis_trigger"
    );
    assert_eq!(
        contract["analysis_runtime_owner_contract"]["behavior_contract"]["query_owner_module"],
        "chapter_analysis_runtime_service::query_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["behavior_contract"]["read_functions"][0],
        "load_chapter_generation_snapshot"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["owner"],
        "chapter_generation_runtime_service::quality_runtime_context_owner"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["rust_owner_map"][2],
        "resolve_generation_quality_runtime_context_from_persisted_sources"
    );
    assert_eq!(
        contract["active_consumers"][0],
        "chapter_batch_generation_runtime_state_service"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("follow up analysis python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_follow_up_analysis_owner_is_rust_only_and_surviving_analysis_runtime_surfaces_are_tracked_by_external_analysis_contracts"
    );
}

#[test]
fn should_publish_retry_routing_owner_contract() {
    let contract = super::build_batch_generation_retry_routing_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::retry_failure_quality_gate_routing"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_persistence_entrypoints"][0],
        "BatchGenerationRetryPersistencePlan::new"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_persistence_entrypoints"][3],
        "BatchGenerationRetryPersistencePlan::persist"
    );
    assert_eq!(
        contract["behavior_contract"]["routing_entrypoints"][0],
        "BatchGenerationGenericFailureRoutingPlan::from_step_error"
    );
    assert_eq!(
        contract["behavior_contract"]["routing_entrypoints"][4],
        "BatchGenerationQualityGateRoutingPlan::persist_and_resolve"
    );
    assert_eq!(
        contract["behavior_contract"]["progression_entrypoints"][1],
        "BatchGenerationRetryProgressionPlan::execute"
    );
    assert_eq!(
        contract["behavior_contract"]["retry_policy_helpers"][2],
        "build_batch_generation_failed_task_error_message"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_state_patch_dependencies"][1],
        "build_retry_quality_runtime_patch_contract_from_workflow_state"
    );
    assert_eq!(
        contract["terminal_runtime_patch_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::terminal_runtime_patch"
    );
    assert_eq!(
        contract["terminal_runtime_patch_owner_contract"]["behavior_contract"]["patch_entrypoints"]
            [0],
        "build_quality_gate_blocked_runtime_state_patch"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["behavior_contract"]["write_functions"][1],
        "upsert_chapter_generation_runtime_snapshot"
    );
    assert_eq!(
        contract["active_consumers"][1],
        "chapter_batch_generation_active_gateway_smoke_service"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("retry routing python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_retry_routing_owner_is_rust_only_and_surviving_retry_quality_gate_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_startup_and_command_projection_owner_contract() {
    let contract = super::build_batch_generation_startup_and_command_projection_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::startup_cancel_resume_task_payload_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["startup_snapshot_entrypoints"][1],
        "BatchGenerationQueuedSnapshotPlan::into_create_response_payload"
    );
    assert_eq!(
        contract["behavior_contract"]["cancel_command_entrypoints"][3],
        "cancel_owned_batch_generation_runtime_command"
    );
    assert_eq!(
        contract["behavior_contract"]["resume_reset_entrypoints"][1],
        "BatchGenerationResumeResetPersistencePlan::into_resume_response_payload"
    );
    assert_eq!(
        contract["behavior_contract"]["response_projection_fields"][0],
        "checkpoint"
    );
    assert_eq!(
        contract["behavior_contract"]["response_projection_fields"][11],
        "can_resume"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_state_seed_dependencies"][0],
        "runtime_state_with_candidate_gateway_metadata"
    );
    assert_eq!(contract["active_consumers"][3], "chapter_batch_generation");
    assert_eq!(
        contract["task_payload_owner_contract"]["owner"],
        "chapter_batch_generation_task_payload_base_service"
    );
    assert_eq!(
        contract["task_payload_owner_contract"]["quality_terminal_status_owner_contract"]["owner"],
        "chapter_batch_generation_task_payload_base_service::quality_terminal_status_owner"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["owner"],
        "chapter_generation_runtime_service::quality_runtime_context_owner"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["owner"],
        "chapter_generation_execution_contract_service::request_runtime_state"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["owner"],
        "chapter_generation_runtime_service::story_repair_quality_context_owner"
    );
    assert_eq!(
        contract["rollback_boundary"]["runtime_state_keys"][7],
        "resumed_from_batch_id"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("startup command python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_startup_command_projection_owner_is_rust_only_and_surviving_startup_cancel_resume_surfaces_are_tracked_by_external_route_contracts"
    );
}

#[test]
fn should_publish_runtime_driver_owner_contract() {
    let contract = super::build_batch_generation_runtime_driver_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_driver_execution_chain"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_lifecycle_entrypoints"][0],
        "BatchGenerationRuntimeLifecyclePlan::start"
    );
    assert_eq!(
        contract["behavior_contract"]["step_execution_entrypoints"][2],
        "PreparedBatchGenerationStepExecution::execute"
    );
    assert_eq!(
        contract["behavior_contract"]["post_write_and_terminal_entrypoints"][4],
        "BatchGenerationPostAnalysisTerminalPlan::execute"
    );
    assert_eq!(
        contract["behavior_contract"]["follow_up_analysis_entrypoints"][1],
        "BatchGenerationFollowUpAnalysisPlan::execute"
    );
    assert_eq!(
        contract["behavior_contract"]["driver_outcome_contract"]["retry_owner"],
        "BatchGenerationAttemptProgression::Retry"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_dependencies"][3],
        "load_recent_batch_story_repair_quality_summary"
    );
    assert_eq!(
        contract["selected_candidate_event_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::selected_candidate_event_owner"
    );
    assert_eq!(
        contract["follow_up_analysis_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::follow_up_analysis_runtime_projection"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["owner"],
        "chapter_generation_runtime_service::story_repair_quality_context_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["behavior_contract"]["write_functions"][1],
        "upsert_chapter_generation_runtime_snapshot"
    );
    assert_eq!(
        contract["active_consumers"][1],
        "chapter_batch_generation_active_gateway_smoke_service"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("runtime driver python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_driver_owner_is_rust_only_and_surviving_driver_orchestration_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_runtime_persistence_owner_contract() {
    let contract = build_batch_generation_runtime_persistence_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_persistence_task_mutation_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["task_mutation_entrypoints"][0],
        "BatchGenerationResumeTaskResetMutationPlan::from_reset_semantics"
    );
    assert_eq!(
        contract["behavior_contract"]["task_stage_helpers"][2],
        "BatchGenerationTaskStage::completed_at_update"
    );
    assert_eq!(
        contract["behavior_contract"]["failed_entry_entrypoints"][2],
        "build_quality_gate_blocked_failed_chapter_entry"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_checkpoint_entrypoints"][6],
        "BatchGenerationRuntimePersistencePlan::persist"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["terminal_runtime_patch_owner_contract"]["owner"],
        "chapter_batch_generation_runtime_state_service::terminal_runtime_patch"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["active_consumers"][2],
        "chapter_batch_generation_runtime_state_service::retry_routing_owner"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_persistence_owner_is_rust_only_and_surviving_task_mutation_failed_entry_surfaces_are_tracked_by_external_persistence_contracts"
    );
}

#[test]
fn should_publish_attempt_input_owner_contract() {
    let contract = build_batch_generation_attempt_input_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::attempt_input_prompt_provider_gateway_execution"
    );
    assert_eq!(
        contract["behavior_contract"]["compat_restore_entrypoints"][0],
        "BatchGenerationAttemptInputPlan::resolve_compat_options"
    );
    assert_eq!(
        contract["behavior_contract"]["prepare_entrypoints"][2],
        "build_single_chapter_research_provider_payload"
    );
    assert_eq!(
        contract["behavior_contract"]["execute_entrypoints"][1],
        "generate_and_persist_batch_chapter_content_with_candidate_route_gateway"
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["owner"],
        "chapter_generation_runtime_service::snapshot_persistence_owner"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["owner"],
        "chapter_generation_execution_contract_service::request_runtime_state"
    );
    assert_eq!(
        contract["active_consumers"][1],
        "chapter_batch_generation_runtime_state_service::runtime_driver_owner"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("attempt input python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_attempt_input_owner_is_rust_only_and_surviving_prompt_provider_gateway_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_quality_payload_owner_contract() {
    let contract = build_batch_generation_quality_payload_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::quality_payload_current_quality_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["plot_analysis_projection_entrypoints"][1],
        "build_current_chapter_quality_summary_from_plot_analysis"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_payload_entrypoints"][1],
        "build_batch_generation_runtime_state_payload_from_current_quality"
    );
    assert_eq!(
        contract["quality_runtime_owner_contract"]["owner"],
        "chapter_generation_runtime_service::quality_runtime_context_owner"
    );
    assert_eq!(
        contract["story_repair_quality_context_owner_contract"]["owner"],
        "chapter_generation_runtime_service::story_repair_quality_context_owner"
    );
    assert_eq!(
        contract["request_runtime_state_owner_contract"]["owner"],
        "chapter_generation_execution_contract_service::request_runtime_state"
    );
    assert_eq!(
        contract["active_consumers"][1],
        "chapter_batch_generation_runtime_state_service::follow_up_analysis_owner"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("quality payload python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_quality_payload_owner_is_rust_only_and_surviving_quality_runtime_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_terminal_semantics_owner_contract() {
    let contract = super::build_batch_generation_terminal_semantics_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::quality_gate_terminal_semantics_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["terminal_resolution_entrypoints"][0],
        "resolve_batch_generation_quality_gate_terminal_semantics"
    );
    assert_eq!(
        contract["task_payload_owner_contract"]["owner"],
        "chapter_batch_generation_task_payload_base_service"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("terminal semantics python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["active_consumers"][2],
        "chapter_batch_generation_active_gateway_smoke_service"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_terminal_semantics_owner_is_rust_only_and_surviving_quality_terminal_surfaces_are_tracked_by_external_task_contracts"
    );
}

#[test]
fn should_publish_runtime_launch_owner_contract() {
    let contract = super::build_batch_generation_runtime_launch_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_launch_session_dispatch"
    );
    assert_eq!(
        contract["behavior_contract"]["execution_input_entrypoints"][0],
        "build_batch_generation_execution_input"
    );
    assert_eq!(
        contract["behavior_contract"]["dispatch_entrypoints"][1],
        "BatchGenerationRuntimeLifecyclePlan::start"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("runtime launch python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["active_consumers"][4],
        "chapter_batch_generation_write_workflow_service::create_launch_owner"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_launch_owner_is_rust_only_and_surviving_launch_dispatch_surfaces_are_tracked_by_external_runtime_contracts"
    );
}

#[test]
fn should_publish_runtime_snapshot_owner_contract() {
    let contract = super::build_batch_generation_runtime_snapshot_owner_contract();

    assert_eq!(
        contract["owner"],
        "chapter_batch_generation_runtime_state_service::runtime_snapshot_merge_write_projection"
    );
    assert_eq!(
        contract["behavior_contract"]["runtime_state_entrypoints"][0],
        "merge_batch_generation_runtime_state"
    );
    assert_eq!(
        contract["behavior_contract"]["snapshot_write_entrypoints"][1],
        "persist_batch_generation_runtime_plan"
    );
    assert_eq!(
        contract["python_source_map"]
            .as_array()
            .expect("runtime snapshot python source map"),
        &Vec::<serde_json::Value>::new()
    );
    assert_eq!(
        contract["snapshot_persistence_owner_contract"]["source_map_closeout_status"]
            ["compat_shell_status"],
        "physically_deleted"
    );
    assert_eq!(
        contract["active_consumers"][3],
        "chapter_batch_generation_runtime_state_service::follow_up_analysis_owner"
    );
    assert_eq!(
        contract["rollback_boundary"]["source_map_policy"],
        "batch_generation_runtime_snapshot_owner_is_rust_only_and_surviving_snapshot_runtime_surfaces_are_tracked_by_external_persistence_contracts"
    );
}

fn test_candidate_gateway_config() -> ChapterCandidateRouteGatewayConfig {
    ChapterCandidateRouteGatewayConfig {
        rust_executor_enabled: true,
        fallback_on_rust_error: false,
        disabled_reason: Some("test batch candidate gateway".to_string()),
        rollback_boundary: "test_batch_candidate_gateway".to_string(),
    }
}

fn build_task(status: &str) -> batch_generation_task::Model {
    batch_generation_task::Model {
        id: "task-1".to_string(),
        project_id: "project-1".to_string(),
        user_id: "user-1".to_string(),
        start_chapter_number: 1,
        chapter_count: 1,
        chapter_ids: json!(["chapter-1"]),
        style_id: None,
        target_word_count: 3000,
        enable_analysis: false,
        status: status.to_string(),
        total_chapters: 1,
        completed_chapters: 0,
        failed_chapters: json!([]),
        current_chapter_id: Some("chapter-1".to_string()),
        current_chapter_number: Some(1),
        current_retry_count: 0,
        max_retries: 3,
        created_at: None,
        started_at: None,
        completed_at: None,
        error_message: None,
    }
}

fn build_snapshot(
    latest_quality_metrics: Option<Value>,
    quality_metrics_summary: Option<Value>,
    workflow_runtime_state: Option<Value>,
) -> batch_generation_snapshot::Model {
    batch_generation_snapshot::Model {
        id: "snapshot-1".to_string(),
        batch_task_id: "task-1".to_string(),
        latest_quality_metrics,
        quality_metrics_history: Some(json!([{"score": 90}])),
        quality_metrics_summary,
        workflow_runtime_state,
        created_at: None,
        updated_at: None,
    }
}

fn build_snapshot_with_runtime_state(
    workflow_runtime_state: Value,
    quality_metrics_history: Option<Value>,
) -> batch_generation_snapshot::Model {
    batch_generation_snapshot::Model {
        id: "snapshot-1".to_string(),
        batch_task_id: "task-1".to_string(),
        latest_quality_metrics: None,
        quality_metrics_history,
        quality_metrics_summary: None,
        workflow_runtime_state: Some(workflow_runtime_state),
        created_at: None,
        updated_at: None,
    }
}

fn build_resume_task() -> ResumeBatchGenerationCommandState {
    ResumeBatchGenerationCommandState {
        batch_id: "task-1".to_string(),
        project_id: "project-1".to_string(),
        status: "failed".to_string(),
        chapter_count: 1,
        chapter_ids: json!(["chapter-2"]),
        target_word_count: 3000,
        total_chapters: 1,
        completed_chapters: 0,
        failed_chapters: json!([]),
        current_retry_count: 0,
        current_chapter_id: Some("chapter-2".to_string()),
        current_chapter_number: Some(2),
        max_retries: 3,
        completed_at: None,
        created_at: None,
    }
}

#[test]
fn should_build_batch_generation_runtime_checkpoint_for_stage() {
    let checkpoint = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::ChapterStarted,
        Some("chapter-3"),
        Some(3),
        2,
        5,
    );

    assert_eq!(checkpoint["phase"], "generating");
    assert_eq!(checkpoint["progress"], 55);
    assert_eq!(checkpoint["status"], "running");
    assert_eq!(checkpoint["last_event"], "chapter_start");
    assert_eq!(checkpoint["last_message"], "正在生成第 3 章...");
    assert_eq!(checkpoint["chapter_id"], "chapter-3");
    assert_eq!(checkpoint["current_chapter_id"], "chapter-3");
    assert_eq!(checkpoint["current_chapter_number"], 3);
    assert_eq!(checkpoint["completed"], 2);
    assert_eq!(checkpoint["total"], 5);
    assert!(checkpoint["analysis_task_id"].is_null());
    assert!(checkpoint["analysis_started_chapter_id"].is_null());
}

#[test]
fn should_compute_batch_running_progress_with_floor_and_clamp() {
    assert_eq!(compute_batch_running_progress(0, 0), 15);
    assert_eq!(compute_batch_running_progress(2, 5), 55);
    assert_eq!(compute_batch_running_progress(5, 5), 95);
    assert_eq!(compute_batch_running_progress(7, 5), 95);
}

#[test]
fn should_build_pending_batch_generation_runtime_checkpoint_for_queue_and_resume() {
    let queued = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Queued,
        None,
        None,
        0,
        4,
    );
    assert_eq!(queued["phase"], "pending");
    assert_eq!(queued["progress"], 0);
    assert_eq!(queued["status"], "pending");
    assert_eq!(queued["last_event"], "queued");
    assert_eq!(queued["last_message"], "批量生成任务已创建，等待开始...");
    assert_eq!(queued["completed"], 0);
    assert_eq!(queued["total"], 4);
    assert!(queued["analysis_task_id"].is_null());

    let resumed = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Resumed {
            include_progress_totals: false,
        },
        Some("chapter-3"),
        Some(3),
        0,
        5,
    );
    assert_eq!(resumed["phase"], "pending");
    assert_eq!(resumed["status"], "pending");
    assert_eq!(resumed["last_event"], "resume");
    assert_eq!(
        resumed["last_message"],
        "批量生成任务已恢复，等待重新开始..."
    );
    assert!(resumed["analysis_task_id"].is_null());
    assert!(resumed.get("completed").is_none());
    assert!(resumed.get("total").is_none());
}

#[test]
fn should_build_pending_batch_generation_runtime_checkpoint_with_progress_totals() {
    let checkpoint = build_pending_batch_generation_runtime_checkpoint(
        "queued",
        "批量生成任务已创建，等待开始...",
        None,
        None,
        Some((0, 4)),
    );

    assert_eq!(checkpoint["phase"], "pending");
    assert_eq!(checkpoint["progress"], 0);
    assert_eq!(checkpoint["status"], "pending");
    assert_eq!(checkpoint["last_event"], "queued");
    assert_eq!(checkpoint["completed"], 0);
    assert_eq!(checkpoint["total"], 4);
    assert!(checkpoint.get("analysis_task_id").is_none());
    assert!(checkpoint["chapter_id"].is_null());
}

#[test]
fn should_build_cancelled_and_failed_runtime_checkpoints() {
    let cancelled = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Cancelled,
        None,
        None,
        2,
        5,
    );
    assert_eq!(cancelled["phase"], "cancelled");
    assert_eq!(cancelled["progress"], 100);
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(cancelled["last_event"], "cancelled");
    assert_eq!(cancelled["last_message"], "批量生成已取消");
    assert!(cancelled["analysis_task_id"].is_null());

    let failed = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Failed(BatchGenerationFailureKind::LoadChapterError),
        Some("chapter-2"),
        Some(2),
        1,
        5,
    );
    assert_eq!(failed["phase"], "failed");
    assert_eq!(failed["progress"], 100);
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["last_event"], "error");
    assert_eq!(failed["last_message"], "批量生成失败：加载章节异常");
    assert!(failed["analysis_task_id"].is_null());
}

#[test]
fn should_resolve_checkpoint_message_for_batch_failure_kind() {
    assert_eq!(
        checkpoint_message_for_batch_generation_failure(BatchGenerationFailureKind::MissingChapter),
        "批量生成失败：章节不存在"
    );
    assert_eq!(
        checkpoint_message_for_batch_generation_failure(
            BatchGenerationFailureKind::LoadChapterError
        ),
        "批量生成失败：加载章节异常"
    );
    assert_eq!(
        checkpoint_message_for_batch_generation_failure(
            BatchGenerationFailureKind::GenerationError
        ),
        "批量生成失败"
    );
}

#[test]
fn should_build_resume_runtime_checkpoint_with_seed_metadata() {
    let checkpoint = build_batch_generation_resume_runtime_checkpoint(
        &build_resume_task(),
        Some(json!({
            "resume_from_batch_id": "task-1",
            "current_retry_count": 0,
            "max_retries": 3,
            "active_story_repair_payload": {
                "summary": "补强前章伏笔",
                "source": "manual_request"
            }
        })),
    );

    assert_eq!(checkpoint["phase"], "pending");
    assert_eq!(checkpoint["progress"], 0);
    assert_eq!(checkpoint["status"], "pending");
    assert_eq!(checkpoint["last_event"], "resume");
    assert_eq!(checkpoint["current_chapter_id"], "chapter-2");
    assert_eq!(checkpoint["current_chapter_number"], 2);
    assert!(checkpoint.get("completed").is_none());
    assert!(checkpoint.get("total").is_none());
    assert_eq!(checkpoint["resume_from_batch_id"], "task-1");
    assert_eq!(checkpoint["current_retry_count"], 0);
    assert_eq!(checkpoint["max_retries"], 3);
    assert_eq!(
        checkpoint["active_story_repair_payload"]["summary"],
        "补强前章伏笔"
    );
}

#[test]
fn should_prepare_resume_restored_runtime_state_owner_contract() {
    let mut task = build_task("failed");
    task.id = "task-resume-owner-1".to_string();
    task.current_retry_count = 2;
    let command_state = ResumeBatchGenerationCommandState::from_task(&task);
    let snapshot = build_snapshot_with_runtime_state(
        json!({
            "phase": "failed",
            "last_event": "error",
            "active_story_repair_payload": {
                "summary": "继续沿用"
            }
        }),
        Some(json!([{"overall_score": 88}])),
    );

    let (restored_runtime_state, existing_workflow_runtime_state) =
        prepare_batch_generation_resume_restored_runtime_state(&command_state, Some(&snapshot))
            .expect("resume launch restored state");

    assert_eq!(
        existing_workflow_runtime_state.expect("workflow runtime state")["phase"],
        "failed"
    );
    let runtime_state_seed = restored_runtime_state
        .runtime_state_seed
        .as_ref()
        .expect("runtime state seed");
    assert_eq!(runtime_state_seed["current_retry_count"], 0);
    assert_eq!(runtime_state_seed["max_retries"], 3);
    assert_eq!(
        runtime_state_seed["resume_from_batch_id"],
        "task-resume-owner-1"
    );
    assert_eq!(
        runtime_state_seed["active_story_repair_payload"]["summary"],
        "继续沿用"
    );
    assert_eq!(
        runtime_state_seed["quality_metrics_history"][0]["overall_score"],
        88
    );
}

#[test]
fn should_restore_valid_batch_contract_without_digest_drift() {
    let target = GenerationTarget::chapter_batch(
        "project-1",
        vec!["chapter-1".to_owned(), "chapter-2".to_owned()],
    );
    let mut packet = StoryPacketV1::new("project-1", target.clone());
    packet.current_chapter_number = Some(1);
    packet.target_word_count = Some(2_800);
    let mut intent = GenerationIntentV1::new(GenerationIntentKind::BatchChapterGenerate, target);
    intent.target_word_count = Some(2_800);
    let contract_snapshot =
        build_generation_contract_snapshot(packet, intent).expect("build batch contract");
    let request_runtime_state = BatchGenerationRequestRuntimeState::new(
        SingleChapterGenerationCompatOptions {
            story_repair_summary: Some("保留旧修复配置".to_owned()),
            ..SingleChapterGenerationCompatOptions::default()
        },
        Some("gpt-4.1".to_owned()),
    );
    let mut workflow_runtime_state = json!({
        "batch_request_runtime_state": request_runtime_state,
        "progress": {"completed": 1, "total": 2},
        "quality": {"status": "passed"},
        "candidate_gateway": {"selected": "candidate-1"},
        "checkpoint": {"stage": "prepared"}
    });
    merge_generation_contract_runtime_snapshot(&mut workflow_runtime_state, &contract_snapshot)
        .expect("merge contract into batch runtime state");
    let workflow_runtime_state: Value = serde_json::from_str(
        &serde_json::to_string(&workflow_runtime_state).expect("serialize runtime state"),
    )
    .expect("deserialize runtime state");

    let persisted_context = BatchGenerationPersistedRuntimeContext::from_sources(
        Some(workflow_runtime_state.clone()),
        None,
        None,
        None,
    );
    let restored_contract = persisted_context
        .generation_contract_snapshot()
        .expect("restore typed batch contract");
    assert_eq!(restored_contract, &contract_snapshot);
    assert_eq!(
        restored_contract.input_digest,
        contract_snapshot.input_digest
    );

    let mut task = build_task("failed");
    task.id = "task-contract-resume".to_owned();
    let command_state = ResumeBatchGenerationCommandState::from_task(&task);
    let persisted_snapshot =
        build_snapshot_with_runtime_state(workflow_runtime_state.clone(), None);
    let (restored_runtime_state, existing_workflow_runtime_state) =
        prepare_batch_generation_resume_restored_runtime_state(
            &command_state,
            Some(&persisted_snapshot),
        )
        .expect("prepare resume with typed contract");

    assert_eq!(
        restored_runtime_state
            .request_runtime_state
            .model_override
            .as_deref(),
        Some("gpt-4.1")
    );
    let existing_workflow_runtime_state =
        existing_workflow_runtime_state.expect("preserve original workflow state");
    assert_eq!(
        read_generation_contract_runtime_snapshot(&existing_workflow_runtime_state),
        GenerationContractSnapshotRead::Valid(Box::new(contract_snapshot))
    );
    assert_eq!(
        existing_workflow_runtime_state["progress"],
        workflow_runtime_state["progress"]
    );
    assert_eq!(
        existing_workflow_runtime_state["quality"],
        workflow_runtime_state["quality"]
    );
    assert_eq!(
        existing_workflow_runtime_state["candidate_gateway"],
        workflow_runtime_state["candidate_gateway"]
    );
    assert_eq!(
        existing_workflow_runtime_state["checkpoint"],
        workflow_runtime_state["checkpoint"]
    );
}

#[test]
fn should_fallback_for_missing_legacy_unsupported_and_malformed_batch_contracts() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::new(
        SingleChapterGenerationCompatOptions {
            story_repair_summary: Some("沿用旧运行态配置".to_owned()),
            story_repair_targets: vec!["保持兼容恢复".to_owned()],
            ..SingleChapterGenerationCompatOptions::default()
        },
        Some("gpt-4.1".to_owned()),
    );
    let base_state = json!({
        "batch_request_runtime_state": request_runtime_state,
        "quality_metrics_summary": {"overall_score": 82}
    });
    let missing_state = base_state.clone();
    let mut legacy_state = base_state.clone();
    legacy_state["story_packet"] = json!({"project_id": "project-1"});
    let mut unsupported_state = base_state.clone();
    unsupported_state["story_packet"] = json!({"schema_version": "generation-contract/v9"});

    let target = GenerationTarget::chapter_batch(
        "project-1",
        vec!["chapter-1".to_owned(), "chapter-2".to_owned()],
    );
    let packet = StoryPacketV1::new("project-1", target.clone());
    let intent = GenerationIntentV1::new(GenerationIntentKind::BatchChapterGenerate, target);
    let contract_snapshot =
        build_generation_contract_snapshot(packet, intent).expect("build batch contract");
    let mut malformed_state = base_state.clone();
    merge_generation_contract_runtime_snapshot(&mut malformed_state, &contract_snapshot)
        .expect("merge contract before corrupting digest");
    malformed_state["story_packet"]["input_digest"] = json!("sha256:corrupted");

    let mut task = build_task("failed");
    task.id = "task-contract-fallback".to_owned();
    let command_state = ResumeBatchGenerationCommandState::from_task(&task);
    for (case, workflow_runtime_state) in [
        ("missing", missing_state),
        ("legacy", legacy_state),
        ("unsupported", unsupported_state),
        ("malformed", malformed_state),
    ] {
        let persisted_context = BatchGenerationPersistedRuntimeContext::from_sources(
            Some(workflow_runtime_state.clone()),
            None,
            None,
            None,
        );
        assert!(
            persisted_context.generation_contract_snapshot().is_none(),
            "{case} contract must use the legacy fallback"
        );
        assert_eq!(
            persisted_context
                .request_runtime_state()
                .model_override
                .as_deref(),
            Some("gpt-4.1"),
            "{case} model override"
        );
        assert_eq!(
            persisted_context
                .request_runtime_state()
                .compat_options
                .story_repair_summary(),
            "沿用旧运行态配置",
            "{case} compat options"
        );

        let snapshot = build_snapshot_with_runtime_state(workflow_runtime_state.clone(), None);
        let (restored_runtime_state, existing_workflow_runtime_state) =
            prepare_batch_generation_resume_restored_runtime_state(&command_state, Some(&snapshot))
                .unwrap_or_else(|error| panic!("{case} resume fallback failed: {error:?}"));
        assert_eq!(
            restored_runtime_state
                .request_runtime_state
                .model_override
                .as_deref(),
            Some("gpt-4.1"),
            "{case} restored model override"
        );
        assert_eq!(
            restored_runtime_state
                .request_runtime_state
                .compat_options
                .story_repair_summary(),
            "沿用旧运行态配置",
            "{case} restored compat options"
        );
        assert_eq!(
            existing_workflow_runtime_state,
            Some(workflow_runtime_state),
            "{case} original workflow state"
        );
    }
}

#[test]
fn should_reject_resume_restore_when_status_is_not_resumable() {
    let command_state = ResumeBatchGenerationCommandState::from_task(&build_task("running"));

    let result = prepare_batch_generation_resume_restored_runtime_state(&command_state, None);

    assert!(matches!(
        result,
        Err(PrepareBatchGenerationResumeRuntimeStateError::InvalidStatus)
    ));
}

#[test]
fn should_allow_resume_restore_when_manual_review_is_telemetry_only() {
    let command_state = ResumeBatchGenerationCommandState::from_task(&build_task("failed"));
    let snapshot = build_snapshot_with_runtime_state(
        json!({
            "active_story_repair_payload": {
                "summary": "需要人工处理",
                "quality_gate_decision": "manual_review",
                "quality_gate_label": "建议继续修复"
            }
        }),
        None,
    );

    let result =
        prepare_batch_generation_resume_restored_runtime_state(&command_state, Some(&snapshot));

    assert!(result.is_ok());
}

#[test]
fn should_build_new_batch_generation_task_runtime_snapshot_for_queue() {
    let snapshot = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Queued,
        None,
        None,
        0,
        4,
    );

    assert_eq!(snapshot["phase"], "pending");
    assert_eq!(snapshot["progress"], 0);
    assert_eq!(snapshot["status"], "pending");
    assert_eq!(snapshot["last_event"], "queued");
    assert_eq!(snapshot["last_message"], "批量生成任务已创建，等待开始...");
    assert_eq!(snapshot["completed"], 0);
    assert_eq!(snapshot["total"], 4);
}

#[test]
fn should_build_batch_generation_queued_snapshot_plan_from_runtime_seed() {
    let plan = BatchGenerationQueuedSnapshotPlan::from_runtime_state_seed(
        4,
        Some(json!({
            "quality_metrics_summary": {"chapter_count": 2},
            "active_story_repair_payload": {"summary": "沿用修复建议"}
        })),
    );

    assert_eq!(plan.runtime_state()["phase"], "pending");
    assert_eq!(plan.runtime_state()["last_event"], "queued");
    assert_eq!(plan.runtime_state()["total"], 4);
    assert_eq!(
        plan.runtime_state()["quality_metrics_summary"]["chapter_count"],
        2
    );
    assert_eq!(
        plan.runtime_state()["active_story_repair_payload"]["summary"],
        "沿用修复建议"
    );
}

#[test]
fn should_expose_response_ready_quality_contract_from_batch_generation_queued_snapshot_plan() {
    let plan = BatchGenerationQueuedSnapshotPlan::from_runtime_state_seed(
        2,
        Some(json!({
            "quality_metrics_summary": {
                "chapter_count": 2,
                "overall_score": 86.0,
                "quality_runtime_context": {
                    "recent_metrics": [
                        {"overall_score": 86}
                    ],
                    "history_scope": "batch"
                }
            },
            "quality_metrics_summary_state": {
                "scope": "batch",
                "chapter_count": 2,
                "first_overall_score": 82.0,
                "last_overall_score": 86.0
            },
            "quality_metrics_history": [
                {"overall_score": 82},
                {"overall_score": 86}
            ],
            "latest_quality_metrics": {
                "overall_score": 86,
                "quality_gate": {
                    "decision": "repair"
                }
            },
            "quality_history_context": {
                "scope": "batch",
                "source": "queued_snapshot_test"
            },
            "active_story_repair_payload": {
                "summary": "沿用批量修复建议",
                "repair_targets": ["压缩说明"],
                "source": "recent_history_summary",
                "scope": "batch"
            }
        })),
    );

    let quality_runtime_context = plan.quality_runtime_context();

    assert_eq!(
        quality_runtime_context
            .quality_metrics_summary
            .as_ref()
            .and_then(|summary| summary.get("chapter_count")),
        Some(&json!(2))
    );
    assert_eq!(
        quality_runtime_context
            .latest_quality_metrics
            .as_ref()
            .and_then(|metrics| metrics.get("overall_score")),
        Some(&json!(86))
    );
    assert_eq!(
        plan.quality_history_context()
            .as_ref()
            .and_then(|context| context.get("source")),
        Some(&json!("queued_snapshot_test"))
    );
    assert_eq!(
        plan.active_story_repair_payload()
            .as_ref()
            .and_then(|payload| payload.get("summary")),
        Some(&json!("沿用批量修复建议"))
    );
}

#[test]
fn should_build_batch_generation_resume_snapshot_plan_from_existing_runtime_state() {
    let plan = BatchGenerationResumeSnapshotPlan::from_resume_checkpoint(
        Some(json!({
            "phase": "failed",
            "last_event": "error",
            "quality_metrics_history": [{"overall_score": 79}]
        })),
        json!({
            "phase": "pending",
            "last_event": "resume",
            "current_chapter_id": "chapter-2"
        }),
    );

    assert_eq!(plan.runtime_state()["phase"], "pending");
    assert_eq!(plan.runtime_state()["last_event"], "resume");
    assert_eq!(plan.runtime_state()["current_chapter_id"], "chapter-2");
    assert_eq!(
        plan.runtime_state()["quality_metrics_history"][0]["overall_score"],
        79
    );
}

#[test]
fn should_merge_object_runtime_state_updates_into_existing_snapshot_state() {
    let merged = merge_batch_generation_runtime_state(
        Some(json!({
            "phase": "generating",
            "progress": 45,
            "checkpoint": {"completed": 1, "total": 3}
        })),
        json!({
            "progress": 60,
            "last_event": "progress"
        }),
    );

    assert_eq!(merged["phase"], "generating");
    assert_eq!(merged["progress"], 60);
    assert_eq!(merged["checkpoint"]["completed"], 1);
    assert_eq!(merged["checkpoint"]["total"], 3);
    assert_eq!(merged["last_event"], "progress");
}

#[test]
fn should_replace_runtime_state_when_existing_snapshot_state_is_not_object() {
    let merged = merge_batch_generation_runtime_state(
        Some(json!(["stale-array-state"])),
        json!({"phase": "pending"}),
    );

    assert_eq!(merged, json!({"phase": "pending"}));
}

#[test]
fn should_replace_runtime_state_when_incoming_snapshot_state_is_not_object() {
    let merged = merge_batch_generation_runtime_state(
        Some(json!({"phase": "generating", "progress": 45})),
        json!(["terminal-array-state"]),
    );

    assert_eq!(merged, json!(["terminal-array-state"]));
}

#[test]
fn should_resolve_batch_generation_task_stage_mutation_contracts() {
    let resume_reset = BatchGenerationTaskStage::ResumeReset;
    assert_eq!(resume_reset.status(0, 5), "pending");
    assert!(matches!(
        resume_reset.started_at_update(),
        TaskTimestampUpdate::Clear
    ));
    assert!(matches!(
        resume_reset.completed_at_update(0, 5),
        TaskTimestampUpdate::Clear
    ));
    assert!(matches!(
        resume_reset.error_message_update(None),
        ModelFieldUpdate::Set(None)
    ));
    assert!(matches!(
        resume_reset.current_retry_count_update(),
        ModelFieldUpdate::Set(0)
    ));
    assert!(matches!(
        resume_reset.current_chapter_id_update(Some("chapter-1")),
        ModelFieldUpdate::Set(Some(ref id)) if id == "chapter-1"
    ));

    let preparing = BatchGenerationTaskStage::Preparing;
    assert_eq!(preparing.status(0, 5), "running");
    assert!(matches!(
        preparing.started_at_update(),
        TaskTimestampUpdate::Now
    ));
    assert!(matches!(
        preparing.completed_at_update(0, 5),
        TaskTimestampUpdate::Clear
    ));
    assert!(matches!(
        preparing.error_message_update(None),
        ModelFieldUpdate::Set(None)
    ));
    assert!(matches!(
        preparing.current_retry_count_update(),
        ModelFieldUpdate::Set(0)
    ));

    let started = BatchGenerationTaskStage::ChapterStarted;
    assert_eq!(started.status(1, 5), "running");
    assert!(matches!(
        started.current_chapter_id_update(Some("chapter-2")),
        ModelFieldUpdate::Set(Some(ref id)) if id == "chapter-2"
    ));
    assert!(matches!(
        started.current_chapter_number_update(Some(2)),
        ModelFieldUpdate::Set(Some(2))
    ));
    assert!(matches!(
        started.total_chapters_update(5),
        ModelFieldUpdate::Set(5)
    ));

    let completed = BatchGenerationTaskStage::ChapterSucceeded;
    assert_eq!(completed.status(5, 5), "completed");
    assert!(matches!(
        completed.completed_at_update(5, 5),
        TaskTimestampUpdate::Now
    ));
    assert!(matches!(
        completed.completed_chapters_update(5),
        ModelFieldUpdate::Set(5)
    ));

    let failed = BatchGenerationTaskStage::Failed;
    assert_eq!(failed.status(3, 5), "failed");
    assert!(matches!(
        failed.error_message_update(Some("boom".to_string())),
        ModelFieldUpdate::Set(Some(ref message)) if message == "boom"
    ));

    let cancelled = BatchGenerationTaskStage::Cancelled;
    assert_eq!(cancelled.status(2, 5), "cancelled");
    assert!(matches!(
        cancelled.completed_at_update(2, 5),
        TaskTimestampUpdate::Now
    ));
    assert!(matches!(
        cancelled.error_message_update(None),
        ModelFieldUpdate::Keep
    ));
}

#[test]
fn should_apply_batch_generation_task_mutation_plan() {
    let now = NaiveDate::from_ymd_opt(2026, 5, 21)
        .expect("valid date")
        .and_hms_opt(0, 35, 0)
        .expect("valid time");
    let mut active: batch_generation_task::ActiveModel = build_task("pending").into();

    BatchGenerationTaskStage::ChapterStarted.apply_to_active_model(
        &mut active,
        super::BatchGenerationTaskStageMutation::new(
            Some("chapter-7"),
            Some(7),
            super::BatchGenerationStepProgress::new(2, 5),
            None,
            now,
        ),
    );

    assert_eq!(active.status, Set("running".to_string()));
    assert_eq!(active.error_message, Set(None));
    assert_eq!(active.completed_chapters, Set(2));
    assert_eq!(
        active.current_chapter_id,
        Set(Some("chapter-7".to_string()))
    );
    assert_eq!(active.current_chapter_number, Set(Some(7)));
    assert_eq!(active.total_chapters, Set(5));
}

#[test]
fn exhausted_retry_counter_cannot_wrap_into_another_attempt() {
    let chapter = crate::services::chapters::test_support::prerequisite_test_chapter(3, None);
    let progress = BatchGenerationStepProgress::new(1, 3);
    let generic = super::BatchGenerationGenericFailureRoutingPlan::from_step_error(
        &chapter,
        &progress,
        i32::MAX,
        i32::MAX,
        BatchGenerationFailureKind::GenerationError,
        "timeout",
    );
    assert!(matches!(
        generic,
        super::BatchGenerationGenericFailureRoutingPlan::Stop(_)
    ));
    assert!(
        super::BatchGenerationQualityGateRoutingPlan::from_terminal_semantics(
            &chapter,
            &progress,
            None,
            i32::MAX,
            i32::MAX,
            BatchGenerationFailedTerminalSemantics {
                kind: BatchGenerationFailedTerminalKind::Retry,
                reason: "retry",
                label: "自动修复后重试".into(),
                review_required: false,
                can_resume: true,
            },
        )
        .is_none()
    );
}

#[test]
fn should_resolve_batch_generation_retry_boundaries() {
    assert!(should_retry_batch_generation_attempt(1, 3));
    assert!(should_retry_batch_generation_attempt(3, 3));
    assert!(!should_retry_batch_generation_attempt(4, 3));
    assert!(!should_retry_batch_generation_attempt(-1, 3));
}

#[test]
fn should_cap_batch_generation_retry_backoff_seconds() {
    assert_eq!(batch_generation_retry_backoff_seconds(0), 1);
    assert_eq!(batch_generation_retry_backoff_seconds(1), 2);
    assert_eq!(batch_generation_retry_backoff_seconds(2), 4);
    assert_eq!(batch_generation_retry_backoff_seconds(3), 8);
    assert_eq!(batch_generation_retry_backoff_seconds(4), 10);
    assert_eq!(batch_generation_retry_backoff_seconds(7), 10);
}

#[test]
fn should_build_batch_generation_retry_waiting_snapshot() {
    let chapter_model = chapter::Model {
        id: "chapter-3".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 3,
        title: "夜航".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 1200,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let progress = BatchGenerationStepProgress::new(1, 5);

    let terminal_semantics = BatchGenerationFailedTerminalSemantics {
        kind: BatchGenerationFailedTerminalKind::Retry,
        reason: "retry",
        label: "自动修复后重试".to_string(),
        review_required: false,
        can_resume: true,
    };
    let plan = super::BatchGenerationRetryPersistencePlan::new(
        &chapter_model,
        &progress,
        2,
        3,
        "provider timeout",
        super::BatchGenerationRetryPersistenceContract::QualityGate { terminal_semantics },
    );
    let snapshot = plan.build_waiting_snapshot();

    assert_eq!(snapshot["phase"], "repair_pending");
    assert_eq!(snapshot["status"], "running");
    assert_eq!(snapshot["last_event"], "chapter_retry");
    assert_eq!(snapshot["current_retry_count"], 2);
    assert_eq!(snapshot["max_retries"], 3);
    assert_eq!(snapshot["retry_backoff_seconds"], 4);
    assert_eq!(snapshot["last_error"], "provider timeout");
    assert_eq!(
        snapshot["last_message"],
        "第 3 章生成失败，4 秒后进行第 2 次重试"
    );
    assert_eq!(snapshot["terminal_reason"], "retry");
    assert_eq!(snapshot["terminal_label"], "自动修复后重试");
    assert_eq!(snapshot["review_required"], false);
    assert_eq!(snapshot["can_resume"], true);
    assert_eq!(snapshot["quality_gate_decision"], "auto_repair");
    assert_eq!(snapshot["quality_gate_label"], "自动修复后重试");
    assert_eq!(snapshot["phase"], "repair_pending");
}

#[test]
fn should_build_generic_batch_generation_retry_waiting_snapshot_without_quality_terminal_fields() {
    let chapter_model = chapter::Model {
        id: "chapter-8".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 8,
        title: "风雨桥".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 1400,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let progress = BatchGenerationStepProgress::new(3, 9);

    let plan = super::BatchGenerationRetryPersistencePlan::new(
        &chapter_model,
        &progress,
        1,
        3,
        "provider timeout",
        super::BatchGenerationRetryPersistenceContract::Generic,
    );
    let snapshot = plan.build_waiting_snapshot();

    assert_eq!(snapshot["status"], "running");
    assert_eq!(snapshot["last_event"], "chapter_retry");
    assert_eq!(snapshot["current_retry_count"], 1);
    assert_eq!(snapshot["max_retries"], 3);
    assert_eq!(snapshot["retry_backoff_seconds"], 2);
    assert_eq!(snapshot["last_error"], "provider timeout");
    assert_eq!(
        snapshot["last_message"],
        "第 8 章生成失败，2 秒后进行第 1 次重试"
    );
    assert!(snapshot.get("terminal_reason").is_none());
    assert!(snapshot.get("terminal_label").is_none());
    assert!(snapshot.get("review_required").is_none());
    assert!(snapshot.get("can_resume").is_none());
    assert!(snapshot.get("quality_gate_decision").is_none());
    assert!(snapshot.get("quality_gate_label").is_none());
    assert_eq!(snapshot["phase"], "generating");
}

#[test]
fn should_build_generic_retry_waiting_snapshot_without_chapter_number() {
    let plan = super::BatchGenerationRetryPersistencePlan::from_step_context(
        "chapter-missing",
        None,
        &BatchGenerationStepProgress::new(1, 5),
        2,
        3,
        "章节 chapter-missing 不存在",
        super::BatchGenerationRetryPersistenceContract::Generic,
    );
    let snapshot = plan.build_waiting_snapshot();

    assert_eq!(snapshot["chapter_id"], "chapter-missing");
    assert!(snapshot["current_chapter_number"].is_null());
    assert_eq!(
        snapshot["last_message"],
        "章节生成失败，4 秒后进行第 2 次重试"
    );
    assert_eq!(snapshot["last_error"], "章节 chapter-missing 不存在");
}

#[test]
fn should_apply_batch_generation_retry_persistence_plan_to_active_model() {
    let chapter_model = chapter::Model {
        id: "chapter-9".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 9,
        title: "雾中灯".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 1600,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let progress = BatchGenerationStepProgress::new(4, 10);
    let plan = super::BatchGenerationRetryPersistencePlan::new(
        &chapter_model,
        &progress,
        2,
        5,
        "generation timeout",
        super::BatchGenerationRetryPersistenceContract::Generic,
    );
    let mut active: batch_generation_task::ActiveModel = build_task("failed").into();

    plan.apply_to_active_model(&mut active);

    assert_eq!(active.status, Set("running".to_string()));
    assert_eq!(active.error_message, Set(None));
    assert_eq!(
        active.current_chapter_id,
        Set(Some("chapter-9".to_string()))
    );
    assert_eq!(active.current_chapter_number, Set(Some(9)));
    assert_eq!(active.current_retry_count, Set(2));
}

#[test]
fn should_restore_batch_runtime_compat_options_from_snapshot_payload() {
    let base_compat_options = SingleChapterGenerationCompatOptions {
        style_id: None,
        enable_analysis: false,
        enable_mcp: true,
        web_research_enabled: false,
        web_research_query: None,
        narrative_perspective: None,
        creative_mode: None,
        story_focus: None,
        plot_stage: None,
        story_creation_brief: None,
        quality_preset: None,
        quality_notes: None,
        story_repair_summary: None,
        story_repair_targets: Vec::new(),
        story_preserve_strengths: Vec::new(),
    };
    let runtime_state_payload = json!({
        "active_story_repair_payload": {
            "summary": "沿用批量修复摘要",
            "repair_targets": ["压缩说明段", "提前冲突触发"],
            "preserve_strengths": ["角色张力"],
            "source": "recent_history_summary",
            "scope": "batch"
        },
        "quality_metrics_summary": {
            "overall_score": 82
        }
    });
    let persisted_runtime_context = BatchGenerationPersistedRuntimeContext::from_sources(
        Some(runtime_state_payload),
        None,
        None,
        None,
    );
    let resolved = restore_batch_generation_runtime_compat_options_from_persisted_runtime_context(
        &base_compat_options,
        &persisted_runtime_context,
    );

    assert_eq!(resolved.story_repair_summary(), "沿用批量修复摘要");
    assert_eq!(
        resolved.story_repair_targets(),
        &["压缩说明段".to_string(), "提前冲突触发".to_string()]
    );
    assert_eq!(
        resolved.story_preserve_strengths(),
        &["角色张力".to_string()]
    );
}

#[test]
fn should_fallback_to_base_compat_options_when_runtime_snapshot_missing() {
    let base_compat_options = SingleChapterGenerationCompatOptions {
        style_id: None,
        enable_analysis: false,
        enable_mcp: true,
        web_research_enabled: false,
        web_research_query: None,
        narrative_perspective: None,
        creative_mode: None,
        story_focus: None,
        plot_stage: None,
        story_creation_brief: None,
        quality_preset: None,
        quality_notes: None,
        story_repair_summary: Some("来自初始请求".to_string()),
        story_repair_targets: vec!["初始目标".to_string()],
        story_preserve_strengths: vec!["初始优势".to_string()],
    };
    let persisted_runtime_context = BatchGenerationPersistedRuntimeContext::default();
    let resolved = restore_batch_generation_runtime_compat_options_from_persisted_runtime_context(
        &base_compat_options,
        &persisted_runtime_context,
    );

    assert_eq!(resolved.story_repair_summary(), "来自初始请求");
    assert_eq!(resolved.story_repair_targets(), &["初始目标".to_string()]);
    assert_eq!(
        resolved.story_preserve_strengths(),
        &["初始优势".to_string()]
    );
}

#[test]
fn should_restore_batch_runtime_compat_options_from_history_only_quality_runtime_context() {
    let base_compat_options = SingleChapterGenerationCompatOptions::default();
    let runtime_state_payload = json!({
        "quality_metrics_history": [
            {
                "overall_score": 82,
                "repair_guidance": {
                    "summary": "沿用批量历史修复建议",
                    "repair_targets": ["压缩说明段", "提前冲突触发"],
                    "preserve_strengths": ["角色张力"]
                }
            }
        ]
    });
    let persisted_runtime_context = BatchGenerationPersistedRuntimeContext::from_sources(
        Some(runtime_state_payload),
        None,
        None,
        None,
    );
    let resolved = restore_batch_generation_runtime_compat_options_from_persisted_runtime_context(
        &base_compat_options,
        &persisted_runtime_context,
    );

    assert_eq!(resolved.story_repair_summary(), "沿用批量历史修复建议");
    assert_eq!(
        resolved.story_repair_targets(),
        &["压缩说明段".to_string(), "提前冲突触发".to_string()]
    );
    assert_eq!(
        resolved.story_preserve_strengths(),
        &["角色张力".to_string()]
    );
}

#[test]
fn should_restore_batch_runtime_compat_options_from_latest_quality_metrics_when_summary_missing() {
    let base_compat_options = SingleChapterGenerationCompatOptions::default();
    let runtime_state_payload = json!({
        "latest_quality_metrics": {
            "overall_score": 82,
            "repair_guidance": {
                "summary": "沿用批量最新修复建议",
                "repair_targets": ["补强节奏", "提前冲突触发"],
                "preserve_strengths": ["角色张力"]
            }
        }
    });
    let persisted_runtime_context = BatchGenerationPersistedRuntimeContext::from_sources(
        Some(runtime_state_payload),
        None,
        None,
        None,
    );
    let resolved = restore_batch_generation_runtime_compat_options_from_persisted_runtime_context(
        &base_compat_options,
        &persisted_runtime_context,
    );

    assert_eq!(resolved.story_repair_summary(), "沿用批量最新修复建议");
    assert_eq!(
        resolved.story_repair_targets(),
        &["补强节奏".to_string(), "提前冲突触发".to_string()]
    );
    assert_eq!(
        resolved.story_preserve_strengths(),
        &["角色张力".to_string()]
    );
}

#[test]
fn should_build_refreshed_batch_runtime_state_with_existing_active_payload_and_recent_history() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::new(
        SingleChapterGenerationCompatOptions {
            style_id: None,
            enable_analysis: false,
            enable_mcp: true,
            web_research_enabled: false,
            web_research_query: None,
            narrative_perspective: None,
            creative_mode: None,
            story_focus: None,
            plot_stage: None,
            story_creation_brief: None,
            quality_preset: None,
            quality_notes: None,
            story_repair_summary: Some("手工摘要".to_string()),
            story_repair_targets: vec!["手工目标".to_string(), "共同目标".to_string()],
            story_preserve_strengths: vec!["手工优势".to_string()],
        },
        Some("model-x".to_string()),
    );
    let existing_active_payload = json!({
        "summary": "运行态摘要",
        "repair_targets": ["共同目标", "运行态目标"],
        "preserve_strengths": ["运行态优势"],
        "source": "current_chapter_quality",
        "source_label": "Current chapter quality",
        "scope": "batch"
    });
    let recent_history_summary = json!({
        "overall_score": 84,
        "repair_guidance": {
            "summary": "历史摘要",
            "repair_targets": ["历史目标", "共同目标"],
            "preserve_strengths": ["历史优势"],
            "focus_areas": ["节奏", "冲突"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "Quality gate",
            "summary": "近期质量波动"
        },
        "quality_runtime_context": {
            "scope": "batch",
            "recent_metrics": [{"score": 84}]
        }
    });

    let payload = build_batch_generation_runtime_state_payload_from_parts_with_explicit_payload(
        &request_runtime_state,
        Some(&existing_active_payload),
        Some(&recent_history_summary),
        None,
    );

    assert_eq!(
        payload["active_story_repair_payload"]["summary"],
        "运行态摘要"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["repair_targets"],
        json!(["共同目标", "运行态目标", "历史目标"])
    );
    assert_eq!(
        payload["active_story_repair_payload"]["preserve_strengths"],
        json!(["运行态优势", "历史优势"])
    );
    assert_eq!(
        payload["active_story_repair_payload"]["source"],
        "manual_plus_recent_history_summary"
    );
    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 84.0);
    assert_eq!(
        payload["quality_history_context"]["recent_metrics"][0]["score"],
        84
    );
}

#[test]
fn should_prefer_snapshot_quality_fields_when_restoring_batch_runtime_compat_options_from_persisted_owner(
) {
    let base_compat_options = SingleChapterGenerationCompatOptions::default();
    let runtime_state_payload = json!({
        "quality_metrics_summary": {
            "overall_score": 71,
            "repair_guidance": {
                "summary": "运行态摘要不应优先",
                "repair_targets": ["运行态目标"],
                "preserve_strengths": ["运行态优势"]
            }
        }
    });
    let snapshot_quality_summary = json!({
        "overall_score": 88,
        "repair_guidance": {
            "summary": "应优先使用快照摘要",
            "repair_targets": ["快照目标"],
            "preserve_strengths": ["快照优势"]
        }
    });

    let persisted_runtime_context = BatchGenerationPersistedRuntimeContext::from_sources(
        Some(runtime_state_payload),
        None,
        Some(snapshot_quality_summary),
        None,
    );
    let resolved = restore_batch_generation_runtime_compat_options_from_persisted_runtime_context(
        &base_compat_options,
        &persisted_runtime_context,
    );

    assert_eq!(resolved.story_repair_summary(), "应优先使用快照摘要");
    assert_eq!(resolved.story_repair_targets(), &["快照目标".to_string()]);
    assert_eq!(
        resolved.story_preserve_strengths(),
        &["快照优势".to_string()]
    );
}

#[test]
fn should_preserve_rust_owned_batch_quality_state_when_refreshing_story_repair_payload() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let existing_active_payload = json!({
        "summary": "运行态摘要",
        "repair_targets": ["运行态目标"],
        "preserve_strengths": ["运行态优势"],
        "source": "current_chapter_quality",
        "source_label": "Current chapter quality",
        "scope": "batch"
    });
    let existing_history = json!([
        {
            "overall_score": 88,
            "quality_gate": {
                "decision": "passed",
                "label": "通过"
            }
        },
        {
            "overall_score": 84,
            "repair_guidance": {
                "summary": "最新建议优先处理节奏",
                "repair_targets": ["最新目标", "历史目标"],
                "preserve_strengths": ["最新优势"],
                "focus_areas": ["节奏", "信息密度"]
            },
            "quality_gate": {
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        }
    ]);
    let existing_summary_state = json!({
        "scope": "batch",
        "chapter_count": 2,
        "first_overall_score": 88.0,
        "last_overall_score": 84.0,
        "overall_score_total": 172.0,
        "recent_history": [
            {
                "overall_score": 88,
                "quality_gate": {"decision": "passed", "label": "通过"}
            },
            {
                "overall_score": 84,
                "repair_guidance": {"focus_areas": ["节奏", "信息密度"]},
                "quality_gate": {"decision": "auto_repair", "label": "建议继续修复"}
            }
        ]
    });
    let existing_quality_summary = json!({
        "overall_score": 84,
        "chapter_count": 2,
        "overall_score_delta": -4.0,
        "overall_score_trend": "falling",
        "recent_focus_areas": ["节奏", "信息密度"],
        "repair_guidance": {
            "summary": "最新建议优先处理节奏",
            "repair_targets": ["最新目标", "历史目标"],
            "preserve_strengths": ["最新优势"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        },
        "quality_runtime_context": {
            "scope": "batch",
            "recent_metrics": [
                {"history_index": 0, "overall_score": 88},
                {"history_index": 1, "overall_score": 84}
            ]
        }
    });
    let refreshed_recent_summary = json!({
        "overall_score": 79,
        "repair_guidance": {
            "summary": "旧聚合摘要",
            "repair_targets": ["旧目标"]
        },
        "quality_gate": {
            "decision": "manual_review",
            "label": "旧聚合标签"
        },
        "quality_runtime_context": {
            "scope": "batch",
            "recent_metrics": [{"score": 79}]
        }
    });
    let latest_quality_metrics = json!({
        "overall_score": 84,
        "repair_guidance": {
            "summary": "最新建议优先处理节奏",
            "repair_targets": ["最新目标", "历史目标"],
            "preserve_strengths": ["最新优势"],
            "focus_areas": ["节奏", "信息密度"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        }
    });

    let payload = super::build_batch_generation_runtime_state_payload_preserving_quality_state(
        &request_runtime_state,
        Some(&existing_active_payload),
        Some(&existing_summary_state),
        Some(&existing_history),
        Some(&existing_quality_summary),
        Some(&refreshed_recent_summary),
        Some(&latest_quality_metrics),
    );

    assert_eq!(
        payload["quality_metrics_history"]
            .as_array()
            .map(|items| items.len()),
        Some(2)
    );
    assert_eq!(payload["quality_metrics_history"][0]["overall_score"], 88);
    assert_eq!(payload["quality_metrics_history"][1]["overall_score"], 84);
    assert_eq!(payload["quality_metrics_summary"]["chapter_count"], 2);
    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 84.0);
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_trend"],
        "falling"
    );
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate"]["decision"],
        "auto_repair"
    );
    assert_eq!(payload["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(
        payload["quality_metrics_summary_state"]["last_overall_score"],
        84.0
    );
    assert_eq!(payload["latest_quality_metrics"]["overall_score"], 84);
    assert_eq!(
        payload["active_story_repair_payload"]["summary"],
        "运行态摘要"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["repair_targets"],
        json!(["运行态目标", "最新目标", "历史目标"])
    );
    assert_eq!(
        payload["active_story_repair_payload"]["preserve_strengths"],
        json!(["运行态优势", "最新优势"])
    );
}

#[test]
fn should_keep_persisted_batch_runtime_context_owner_contract() {
    let context = BatchGenerationPersistedRuntimeContext::from_snapshot(Some(
        build_snapshot_with_runtime_state(
            json!({
                "batch_request_runtime_state": BatchGenerationRequestRuntimeState::new(
                    SingleChapterGenerationCompatOptions {
                        story_repair_summary: Some("来自运行时请求".to_string()),
                        story_repair_targets: vec!["补强节奏".to_string()],
                        ..SingleChapterGenerationCompatOptions::default()
                    },
                    Some("gpt-4.1".to_string())
                ),
                "active_story_repair_payload": {
                    "summary": "来自运行时活动修复",
                    "repair_targets": ["补强节奏"],
                    "scope": "batch"
                },
                "quality_metrics_history": [
                    {"overall_score": 81}
                ],
                "quality_metrics_summary_state": {
                    "chapter_count": 2
                },
                "quality_metrics_summary": {
                    "overall_score": 84
                },
                "latest_quality_metrics": {
                    "overall_score": 85
                }
            }),
            Some(json!([
                {"overall_score": 91}
            ])),
        ),
    ));

    assert!(context.has_workflow_runtime_state());
    assert_eq!(
        context.request_runtime_state().model_override.as_deref(),
        Some("gpt-4.1")
    );
    assert_eq!(
        context
            .explicit_story_repair_payload()
            .and_then(|payload| payload.get("summary")),
        Some(&json!("来自运行时活动修复"))
    );
    assert_eq!(
        context.quality_metrics_history(),
        Some(&json!([
            {"overall_score": 91}
        ]))
    );
    assert_eq!(
        context.quality_metrics_summary_state(),
        Some(&json!({
            "chapter_count": 2
        }))
    );
    assert_eq!(
        context.quality_metrics_summary(),
        Some(&json!({
            "overall_score": 84
        }))
    );
    assert_eq!(
        context.latest_quality_metrics(),
        Some(&json!({
            "overall_score": 85
        }))
    );
}

#[test]
fn should_prefer_snapshot_quality_fields_in_persisted_batch_runtime_context_owner() {
    let context = BatchGenerationPersistedRuntimeContext::from_snapshot(Some(
        batch_generation_snapshot::Model {
            id: "snapshot-1".to_string(),
            batch_task_id: "task-1".to_string(),
            latest_quality_metrics: Some(json!({
                "overall_score": 91
            })),
            quality_metrics_history: Some(json!([
                {"overall_score": 88},
                {"overall_score": 91}
            ])),
            quality_metrics_summary: Some(json!({
                "overall_score": 91,
                "scope": "batch"
            })),
            workflow_runtime_state: Some(json!({
                "batch_request_runtime_state": BatchGenerationRequestRuntimeState::new(
                    SingleChapterGenerationCompatOptions::default(),
                    Some("gpt-4.1".to_string())
                ),
                "latest_quality_metrics": {
                    "overall_score": 77
                },
                "quality_metrics_history": [
                    {"overall_score": 70}
                ],
                "quality_metrics_summary_state": {
                    "chapter_count": 2
                },
                "quality_metrics_summary": {
                    "overall_score": 77
                }
            })),
            created_at: None,
            updated_at: None,
        },
    ));

    assert_eq!(
        context.latest_quality_metrics(),
        Some(&json!({
            "overall_score": 91
        }))
    );
    assert_eq!(
        context.quality_metrics_history(),
        Some(&json!([
            {"overall_score": 88},
            {"overall_score": 91}
        ]))
    );
    assert_eq!(
        context.quality_metrics_summary(),
        Some(&json!({
            "overall_score": 91,
            "scope": "batch"
        }))
    );
    assert_eq!(
        context.quality_metrics_summary_state(),
        Some(&json!({
            "chapter_count": 2
        }))
    );
}

#[test]
fn should_build_batch_runtime_state_payload_with_fresh_latest_quality_metrics() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let quality_summary = json!({
        "overall_score": 84,
        "repair_guidance": {
            "summary": "聚合摘要",
            "repair_targets": ["历史目标"],
            "preserve_strengths": ["历史优势"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        },
        "quality_runtime_context": {
            "scope": "batch",
            "recent_metrics": [{"score": 84}]
        }
    });
    let latest_quality_metrics = json!({
        "overall_score": 84,
        "pacing_score": 7.6,
        "repair_guidance": {
            "summary": "最新建议优先处理节奏",
            "repair_targets": ["最新目标", "历史目标"],
            "preserve_strengths": ["最新优势"],
            "focus_areas": ["节奏", "信息密度"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        }
    });

    let payload = super::build_batch_generation_runtime_state_payload_from_current_quality(
        &request_runtime_state,
        None,
        None,
        None,
        &quality_summary,
        Some(&latest_quality_metrics),
    );

    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 84.0);
    assert_eq!(payload["latest_quality_metrics"]["overall_score"], 84);
    assert_eq!(payload["latest_quality_metrics"]["pacing_score"], 7.6);
    assert_eq!(
        payload["latest_quality_metrics"]["quality_gate"]["decision"],
        "auto_repair"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["summary"],
        "最新建议优先处理节奏"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["repair_targets"],
        json!(["最新目标", "历史目标"])
    );
    assert_eq!(
        payload["active_story_repair_payload"]["preserve_strengths"],
        json!(["最新优势"])
    );
    assert_eq!(
        payload["active_story_repair_payload"]["focus_areas"],
        json!(["节奏", "信息密度"])
    );
    assert_eq!(
        payload["quality_metrics_history"],
        json!([{
            "overall_score": 84,
            "pacing_score": 7.6,
            "repair_guidance": {
                "summary": "最新建议优先处理节奏",
                "repair_targets": ["最新目标", "历史目标"],
                "preserve_strengths": ["最新优势"],
                "focus_areas": ["节奏", "信息密度"]
            },
            "quality_gate": {
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        }])
    );
}

#[test]
fn should_append_fresh_latest_quality_metrics_into_existing_history() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let quality_summary = json!({
        "overall_score": 84,
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        }
    });
    let existing_history = json!([
        {
            "overall_score": 81,
            "quality_gate": {
                "decision": "passed",
                "label": "通过"
            }
        }
    ]);
    let latest_quality_metrics = json!({
        "overall_score": 84,
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        }
    });

    let payload = super::build_batch_generation_runtime_state_payload_from_current_quality(
        &request_runtime_state,
        None,
        None,
        Some(&existing_history),
        &quality_summary,
        Some(&latest_quality_metrics),
    );

    assert_eq!(payload["quality_metrics_history"][0]["overall_score"], 81);
    assert_eq!(payload["quality_metrics_history"][1]["overall_score"], 84);
    assert_eq!(payload["quality_metrics_summary"]["chapter_count"], 2);
    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 84.0);
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_delta"],
        3.0
    );
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_trend"],
        "rising"
    );
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate_counts"]["passed"],
        1
    );
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate_counts"]["auto_repair"],
        1
    );
    assert_eq!(payload["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(
        payload["quality_metrics_summary_state"]["last_overall_score"],
        84.0
    );
}

#[test]
fn should_trim_quality_metrics_history_to_twenty_items() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let quality_summary = json!({"overall_score": 90});
    let existing_history = Value::Array(
        (0..20)
            .map(|index| json!({"overall_score": index}))
            .collect(),
    );
    let latest_quality_metrics = json!({"overall_score": 20});

    let payload = super::build_batch_generation_runtime_state_payload_from_current_quality(
        &request_runtime_state,
        None,
        None,
        Some(&existing_history),
        &quality_summary,
        Some(&latest_quality_metrics),
    );

    let history = payload["quality_metrics_history"]
        .as_array()
        .expect("history should be an array");
    assert_eq!(history.len(), 20);
    assert_eq!(
        history.first().and_then(|item| item.get("overall_score")),
        Some(&json!(1))
    );
    assert_eq!(
        history.last().and_then(|item| item.get("overall_score")),
        Some(&json!(20))
    );
    assert_eq!(payload["quality_metrics_summary"]["chapter_count"], 20);
    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 20.0);
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_delta"],
        19.0
    );
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_trend"],
        "rising"
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["chapter_count"],
        20
    );
}

#[test]
fn should_build_batch_runtime_state_summary_from_rust_owned_history() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let fallback_quality_summary = json!({
        "overall_score": 84,
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        },
        "quality_runtime_context": {
            "scope": "batch",
            "recent_metrics": [{"score": 84}]
        }
    });
    let existing_history = json!([
        {
            "overall_score": 88,
            "repair_guidance": {
                "summary": "保持优势",
                "repair_targets": ["压缩铺垫"],
                "preserve_strengths": ["尾章钩子"],
                "focus_areas": ["pacing"]
            },
            "quality_gate": {
                "decision": "passed",
                "label": "当前章节通过"
            }
        }
    ]);
    let latest_quality_metrics = json!({
        "overall_score": 84,
        "repair_guidance": {
            "summary": "建议继续修复",
            "repair_targets": ["强化动机"],
            "preserve_strengths": ["人物口吻"],
            "focus_areas": ["character"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复",
            "failed_metrics": [{"label": "Character"}]
        }
    });

    let payload = super::build_batch_generation_runtime_state_payload_from_current_quality(
        &request_runtime_state,
        None,
        None,
        Some(&existing_history),
        &fallback_quality_summary,
        Some(&latest_quality_metrics),
    );

    assert_eq!(payload["quality_metrics_summary"]["chapter_count"], 2);
    assert_eq!(payload["quality_metrics_summary"]["overall_score"], 84.0);
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_delta"],
        -4.0
    );
    assert_eq!(
        payload["quality_metrics_summary"]["overall_score_trend"],
        "falling"
    );
    assert_eq!(
        payload["quality_metrics_summary"]["recent_focus_areas"],
        json!(["character", "pacing"])
    );
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate"]["decision"],
        "auto_repair"
    );
    assert_eq!(
        payload["quality_history_context"]["recent_metrics"]
            .as_array()
            .map(|items| items.len()),
        Some(2)
    );
    assert_eq!(payload["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(
        payload["quality_metrics_summary_state"]["first_overall_score"],
        88.0
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["last_overall_score"],
        84.0
    );
}

#[test]
fn should_advance_batch_quality_summary_state_from_existing_runtime_state() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::default();
    let quality_summary = json!({"overall_score": 84});
    let existing_summary_state = json!({
        "scope": "batch",
        "chapter_count": 1,
        "first_overall_score": 88.0,
        "last_overall_score": 88.0,
        "recent_history": [{
            "overall_score": 88,
            "repair_guidance": {"focus_areas": ["pacing"]},
            "quality_gate": {"decision": "passed"}
        }],
        "overall_score_total": 88.0,
        "pacing_score_total": 8.2,
        "pacing_score_count": 1
    });
    let existing_history = json!([
        {
            "overall_score": 88,
            "pacing_score": 8.2,
            "repair_guidance": {"focus_areas": ["pacing"]},
            "quality_gate": {"decision": "passed"}
        }
    ]);
    let latest_quality_metrics = json!({
        "overall_score": 84,
        "pacing_score": 7.6,
        "repair_guidance": {"focus_areas": ["character"]},
        "quality_gate": {"decision": "auto_repair"}
    });

    let payload = super::build_batch_generation_runtime_state_payload_from_current_quality(
        &request_runtime_state,
        None,
        Some(&existing_summary_state),
        Some(&existing_history),
        &quality_summary,
        Some(&latest_quality_metrics),
    );

    assert_eq!(payload["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(
        payload["quality_metrics_summary_state"]["first_overall_score"],
        88.0
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["last_overall_score"],
        84.0
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["overall_score_total"],
        172.0
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["pacing_score_total"],
        15.8
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["pacing_score_count"],
        2
    );
}

#[test]
fn should_build_resume_runtime_checkpoint_for_single_generation_task() {
    let mut single_task = build_task("failed");
    single_task.chapter_count = 1;
    single_task.chapter_ids = json!(["chapter-1"]);
    single_task.current_chapter_id = Some("chapter-1".to_string());
    single_task.current_chapter_number = Some(3);

    let command_state = ResumeBatchGenerationCommandState::from_task(&single_task);
    let semantics = command_state.resolve_runtime_semantics();
    let with_chapter = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Resumed {
            include_progress_totals: semantics.include_progress_totals,
        },
        semantics.current_chapter_id.as_deref(),
        semantics.current_chapter_number,
        0,
        command_state.total_chapters,
    );
    assert_eq!(with_chapter["phase"], "pending");
    assert_eq!(with_chapter["progress"], 0);
    assert_eq!(with_chapter["status"], "pending");
    assert_eq!(with_chapter["last_event"], "resume");
    assert_eq!(
        with_chapter["last_message"],
        "批量生成任务已恢复，等待重新开始..."
    );
    assert_eq!(with_chapter["chapter_id"], "chapter-1");
    assert_eq!(with_chapter["current_chapter_id"], "chapter-1");
    assert_eq!(with_chapter["current_chapter_number"], 3);
    assert!(with_chapter.get("completed").is_none());
    assert!(with_chapter.get("total").is_none());
}

#[test]
fn should_resolve_resume_reset_semantics_for_single_generation_task() {
    let mut single_task = build_task("failed");
    single_task.chapter_count = 1;
    single_task.current_chapter_id = Some("chapter-9".to_string());
    single_task.current_chapter_number = Some(9);
    single_task.completed_chapters = 1;
    single_task.failed_chapters = json!([{"chapter_id": "chapter-9"}]);
    single_task.current_retry_count = 2;

    let reset_plan =
        ResumeBatchGenerationCommandState::from_task(&single_task).resolve_reset_semantics();

    assert_eq!(reset_plan.current_chapter_id.as_deref(), Some("chapter-9"));
    assert_eq!(reset_plan.current_chapter_number, Some(9));
    assert_eq!(reset_plan.completed_chapters, 0);
    assert_eq!(reset_plan.failed_chapters, json!([]));
    assert_eq!(reset_plan.current_retry_count, 0);
}

#[test]
fn should_resolve_resume_reset_semantics_for_batch_generation_task() {
    let mut batch_task = build_task("cancelled");
    batch_task.chapter_count = 3;
    batch_task.chapter_ids = json!(["chapter-1", "chapter-2", "chapter-3"]);
    batch_task.current_chapter_id = Some("chapter-2".to_string());
    batch_task.current_chapter_number = Some(2);
    batch_task.completed_chapters = 2;
    batch_task.failed_chapters = json!([{"chapter_id": "chapter-2"}]);
    batch_task.current_retry_count = 1;

    let reset_plan =
        ResumeBatchGenerationCommandState::from_task(&batch_task).resolve_reset_semantics();

    assert!(reset_plan.current_chapter_id.is_none());
    assert!(reset_plan.current_chapter_number.is_none());
    assert_eq!(reset_plan.completed_chapters, 0);
    assert_eq!(reset_plan.failed_chapters, json!([]));
    assert_eq!(reset_plan.current_retry_count, 0);
}

#[test]
fn should_clear_batch_resume_runtime_position_and_progress() {
    let mut batch_task = build_task("cancelled");
    batch_task.chapter_count = 3;
    batch_task.chapter_ids = json!(["chapter-1", "chapter-2", "chapter-3"]);
    batch_task.total_chapters = 3;
    batch_task.completed_chapters = 2;
    batch_task.current_chapter_id = Some("chapter-2".to_string());
    batch_task.current_chapter_number = Some(2);

    let command_state = ResumeBatchGenerationCommandState::from_task(&batch_task);
    let reset_plan = command_state.resolve_reset_semantics();
    assert!(reset_plan.current_chapter_id.is_none());
    assert!(reset_plan.current_chapter_number.is_none());

    let checkpoint = reset_plan.build_resume_checkpoint(command_state.total_chapters);
    assert_eq!(checkpoint["phase"], "pending");
    assert_eq!(checkpoint["progress"], 0);
    assert_eq!(checkpoint["status"], "pending");
    assert_eq!(checkpoint["last_event"], "resume");
    assert_eq!(
        checkpoint["last_message"],
        "批量生成任务已恢复，等待重新开始..."
    );
    assert!(checkpoint["chapter_id"].is_null());
    assert!(checkpoint["current_chapter_id"].is_null());
    assert!(checkpoint["current_chapter_number"].is_null());
    assert_eq!(checkpoint["completed"], 0);
    assert_eq!(checkpoint["total"], 3);
}

#[test]
fn should_keep_resume_reset_semantics_contract_through_runtime_state() {
    let semantics = ResumeResetSemantics {
        status: "pending",
        current_chapter_id: Some("chapter-2".to_string()),
        current_chapter_number: Some(2),
        include_progress_totals: false,
        completed_chapters: 0,
        failed_chapters: json!([]),
        current_retry_count: 0,
    };

    let checkpoint = semantics.build_resume_checkpoint(6);
    assert_eq!(checkpoint["status"], "pending");
    assert_eq!(checkpoint["last_event"], "resume");
    assert_eq!(checkpoint["chapter_id"], "chapter-2");
    assert_eq!(checkpoint["current_chapter_number"], 2);
    assert!(checkpoint.get("completed").is_none());
    assert!(checkpoint.get("total").is_none());
}

#[test]
fn should_build_cancelled_runtime_checkpoint_with_terminal_progress() {
    let checkpoint = build_batch_generation_runtime_checkpoint_for_stage(
        BatchGenerationSnapshotStage::Cancelled,
        None,
        None,
        2,
        5,
    );

    assert_eq!(checkpoint["phase"], "cancelled");
    assert_eq!(checkpoint["progress"], 100);
    assert_eq!(checkpoint["status"], "cancelled");
    assert_eq!(checkpoint["last_event"], "cancelled");
    assert_eq!(checkpoint["last_message"], "批量生成已取消");
    assert_eq!(checkpoint["completed"], 2);
    assert_eq!(checkpoint["total"], 5);
    assert!(checkpoint["chapter_id"].is_null());
    assert!(checkpoint["current_chapter_id"].is_null());
}

#[test]
fn should_build_cancelled_persistence_plan_with_merged_status_payload_owner() {
    let mut task = build_task("running");
    task.id = "task-22".to_string();
    task.project_id = "project-7".to_string();
    task.total_chapters = 5;
    task.completed_chapters = 2;
    task.current_chapter_id = Some("chapter-3".to_string());
    task.current_chapter_number = Some(3);

    let snapshot = build_snapshot(
        Some(json!({"score": 91})),
        Some(json!({"summary": "ok"})),
        Some(json!({
            "progress": 55,
            "phase": "generating",
            "status": "running",
            "active_story_repair_payload": {
                "mode": "repair"
            },
            "quality_metrics_history": [{"score": 90}]
        })),
    );

    let payload = super::BatchGenerationCancelledPersistencePlan::from_sources(&task)
        .response_payload_for_test(Some(&snapshot));

    assert_eq!(payload["batch_id"], "task-22");
    assert_eq!(payload["project_id"], "project-7");
    assert_eq!(payload["message"], "Batch generation cancelled");
    assert_eq!(payload["completed_chapters"], 2);
    assert_eq!(payload["total_chapters"], 5);
    assert_eq!(payload["status"], "cancelled");
    assert_eq!(payload["stage_code"], "6.writing.cancelled");
    assert_eq!(payload["checkpoint"]["status"], "cancelled");
    assert_eq!(payload["checkpoint"]["phase"], "cancelled");
    assert_eq!(payload["checkpoint"]["last_event"], "cancelled");
    assert_eq!(payload["checkpoint"]["last_message"], "批量生成已取消");
    assert_eq!(payload["checkpoint"]["completed"], 2);
    assert_eq!(payload["checkpoint"]["total"], 5);
    assert_eq!(payload["latest_quality_metrics"]["score"], 91);
    assert_eq!(payload["quality_metrics_history"][0]["score"], 90);
    assert_eq!(payload["quality_metrics_summary"]["summary"], "ok");
    assert_eq!(payload["active_story_repair_payload"]["mode"], "repair");
    assert_eq!(payload["terminal_reason"], "cancelled");
    assert_eq!(payload["terminal_label"], "已取消");
    assert_eq!(payload["review_required"], false);
    assert_eq!(payload["can_resume"], true);
}

#[test]
fn should_prepare_cancel_persistence_plan_from_runtime_owner() {
    let mut task = build_task("running");
    task.id = "task-cancel-owner-1".to_string();
    task.project_id = "project-cancel-1".to_string();
    task.total_chapters = 2;
    task.completed_chapters = 1;
    task.current_chapter_id = Some("chapter-2".to_string());
    task.current_chapter_number = Some(2);

    let snapshot = build_snapshot(
        None,
        None,
        Some(json!({
            "progress": 55,
            "phase": "generating",
            "status": "running"
        })),
    );

    let persistence_plan = prepare_batch_generation_cancel_persistence_plan(&task)
        .expect("running task should prepare cancel persistence plan");
    let payload = persistence_plan.response_payload_for_test(Some(&snapshot));

    assert_eq!(payload["batch_id"], "task-cancel-owner-1");
    assert_eq!(payload["status"], "cancelled");
    assert_eq!(payload["message"], "Batch generation cancelled");
    assert_eq!(payload["checkpoint"]["phase"], "cancelled");
}

#[test]
fn should_reject_terminal_status_inside_cancel_prepare_runtime_owner() {
    let mut task = build_task("cancelled");
    task.id = "task-cancel-owner-2".to_string();

    let error = prepare_batch_generation_cancel_persistence_plan(&task)
        .expect_err("cancelled task should fail cancel preparation");

    assert!(matches!(
        error,
        PrepareBatchGenerationCancelPersistenceError::InvalidStatus(ref status)
            if status == "cancelled"
    ));
    assert_eq!(
        error.detail_message(),
        "Cannot cancel task in status cancelled"
    );
}

async fn seed_cancel_runtime_owner_fixture(
    db: &DatabaseConnection,
    batch_id: &str,
    user_id: &str,
) -> batch_generation_task::Model {
    let now = chrono::Utc::now().naive_utc();

    let task = batch_generation_task::ActiveModel {
        id: Set(batch_id.to_string()),
        project_id: Set("project-cancel-db-smoke".to_string()),
        user_id: Set(user_id.to_string()),
        start_chapter_number: Set(2),
        chapter_count: Set(3),
        chapter_ids: Set(json!([
            "chapter-cancel-2",
            "chapter-cancel-3",
            "chapter-cancel-4"
        ])),
        style_id: Set(None),
        target_word_count: Set(2800),
        enable_analysis: Set(true),
        status: Set("running".to_string()),
        total_chapters: Set(3),
        completed_chapters: Set(1),
        failed_chapters: Set(json!([])),
        current_chapter_id: Set(Some("chapter-cancel-3".to_string())),
        current_chapter_number: Set(Some(3)),
        current_retry_count: Set(0),
        max_retries: Set(3),
        created_at: Set(Some(now)),
        started_at: Set(Some(now)),
        completed_at: Set(None),
        error_message: Set(None),
    }
    .insert(db)
    .await
    .expect("insert cancel db smoke task");

    batch_generation_snapshot::ActiveModel {
        id: Set(format!("snapshot-{batch_id}")),
        batch_task_id: Set(batch_id.to_string()),
        latest_quality_metrics: Set(Some(json!({
            "overall_score": 89.0,
            "source": "cancel-db-smoke"
        }))),
        quality_metrics_history: Set(None),
        quality_metrics_summary: Set(Some(json!({
            "chapter_count": 1,
            "avg_score": 89.0
        }))),
        workflow_runtime_state: Set(Some(json!({
            "phase": "generating",
            "progress": 48,
            "last_event": "selected_candidate",
            "last_message": "Rust cancel smoke before cancellation",
            "candidate_gateway": {
                "execution_path": "rust_candidate_executor",
                "fallback_applied": false,
                "rollback_boundary": "python_candidate_executor_fallback",
                "rust_error": null
            },
            "active_story_repair_payload": {
                "scope": "batch",
                "mode": "cancel-db-smoke"
            }
        }))),
        created_at: Set(Some(now)),
        updated_at: Set(Some(now)),
    }
    .insert(db)
    .await
    .expect("insert cancel db smoke snapshot");
    task
}

fn analysis_key(task_id: Option<&str>, retry_count: i32) -> AnalysisAttemptKey {
    AnalysisAttemptKey {
        task_id: task_id.map(str::to_owned),
        retry_count,
    }
}

async fn seed_direct_analysis_checkpoint(
    db: &DatabaseConnection,
    task: &batch_generation_task::Model,
    retry: i32,
) {
    let generated = GeneratedChapterResult {
        chapter_id: task.current_chapter_id.clone().unwrap(),
        chapter_number: task.current_chapter_number.unwrap(),
        ..Default::default()
    };
    let start = super::BatchGenerationAnalysisStartedPersistencePlan::from_generated_result(
        None, &generated, retry,
    );
    super::upsert_batch_generation_runtime_snapshot(db, &task.id, start.started_snapshot)
        .await
        .unwrap();
}

fn attempt_for_task(
    task: &batch_generation_task::Model,
) -> super::chapter_commit::ChapterAttempt<'_> {
    super::chapter_commit::ChapterAttempt::from_task(
        task,
        task.current_chapter_id.as_deref().unwrap(),
    )
}

fn preparation_session(user_id: String) -> BatchGenerationRuntimeSession {
    BatchGenerationRuntimeSession {
        user_id,
        total_chapters: 3,
        target_word_count: 2800,
        compat_options: Default::default(),
        ai_config: AIConfig::default(),
        role_policy_context: None,
        candidate_gateway_config: test_candidate_gateway_config(),
    }
}

fn retry_plan_for_running_task() -> super::BatchGenerationRetryPersistencePlan {
    super::BatchGenerationRetryPersistencePlan::from_step_context(
        "chapter-cancel-3",
        Some(3),
        &BatchGenerationStepProgress::new(1, 3),
        1,
        3,
        "transient",
        super::BatchGenerationRetryPersistenceContract::Generic,
    )
}

#[tokio::test]
async fn retry_backoff_stops_on_remote_cancellation_or_takeover() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_retry_backoff_stops(&db).await;
}

async fn assert_retry_backoff_stops(db: &DatabaseConnection) {
    use super::follow_up_analysis_owner::FollowUpAnalysisError;
    use tokio::time::{timeout, Duration};

    for (scenario, event, expected_retry) in [
        ("generic", "chapter_retry", 3),
        ("quality", "chapter_retry", 3),
        ("analysis", "analysis_retry", 1),
    ] {
        let id = format!("backoff-{scenario}");
        let task = seed_cancel_runtime_owner_fixture(db, &id, "user-backoff").await;
        let mut active: batch_generation_task::ActiveModel = task.into();
        active.current_retry_count = Set(if scenario == "analysis" { 1 } else { 2 });
        let task = active.update(db).await.unwrap();
        let started_at = task.started_at.unwrap();
        let attempt = attempt_for_task(&task);
        let wait = async {
            if scenario == "analysis" {
                seed_direct_analysis_checkpoint(db, &task, 1).await;
                let plan = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
                    3,
                    "timeout".into(),
                    1,
                );
                assert!(matches!(
                    plan.persist_and_resolve(db, &attempt, analysis_key(None, 1))
                        .await,
                    Err(FollowUpAnalysisError::Checkpoint)
                ));
                return;
            }
            let mut chapter =
                crate::services::chapters::test_support::prerequisite_test_chapter(3, None);
            chapter.id = attempt.chapter_id.into();
            let progress = BatchGenerationStepProgress::new(1, 3);
            let outcome = if scenario == "quality" {
                super::BatchGenerationQualityGateRoutingPlan::from_terminal_semantics(
                    &chapter,
                    &progress,
                    None,
                    attempt.retry,
                    task.max_retries,
                    BatchGenerationFailedTerminalSemantics {
                        kind: BatchGenerationFailedTerminalKind::Retry,
                        reason: "retry",
                        label: "自动修复后重试".into(),
                        review_required: false,
                        can_resume: true,
                    },
                )
                .unwrap()
                .persist_and_resolve(db, &attempt)
                .await
            } else {
                super::BatchGenerationGenericFailureRoutingPlan::from_step_error(
                    &chapter,
                    &progress,
                    attempt.retry,
                    task.max_retries,
                    BatchGenerationFailureKind::GenerationError,
                    "timeout",
                )
                .persist_and_resolve(db, &attempt, Some(attempt.chapter_id))
                .await
            };
            assert_eq!(
                outcome,
                BatchGenerationAttemptProgression::Driver(
                    BatchGenerationRuntimeDriverProgression::Stop
                )
            );
        };
        let read = || batch_generation_task::Entity::find_by_id(&id).one(db);
        let snapshot = || super::load_chapter_generation_snapshot(db, &id);
        let replace = async {
            // 不通知本地令牌，等重试事务提交后再模拟别的进程取消或接管。
            let checkpoint = loop {
                let row = snapshot().await.unwrap().unwrap();
                if row.workflow_runtime_state.as_ref().unwrap()["last_event"] == event {
                    break row;
                }
                tokio::task::yield_now().await;
            };
            let current = read().await.unwrap().unwrap();
            assert_eq!(current.current_retry_count, expected_retry);
            let mut active: batch_generation_task::ActiveModel = current.into();
            if scenario == "generic" {
                active.status = Set("cancelled".into());
            } else {
                active.started_at = Set(Some(started_at + chrono::Duration::seconds(1)));
            }
            (active.update(db).await.unwrap(), checkpoint)
        };
        let (_, (current, checkpoint)) = timeout(Duration::from_secs(6), async {
            tokio::join!(
                super::chapter_commit::RUN_STARTED_AT.scope(started_at, wait),
                replace
            )
        })
        .await
        .expect("退避时应主动识别执行权变化");
        assert_eq!(read().await.unwrap(), Some(current));
        assert_eq!(snapshot().await.unwrap(), Some(checkpoint));
    }
}

#[tokio::test]
async fn preparation_backoff_cannot_consume_a_newer_retry() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "superseded-preparation";
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    let session = preparation_session(task.user_id);
    let progress = BatchGenerationStepProgress::new(1, 3);
    let read = || batch_generation_task::Entity::find_by_id(id).one(&db);
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    // 不建章节表，首次加载必然进入退避。另一执行者推进后，旧轮次不能将新任务标为失败。
    let newer = async {
        while read().await.unwrap().unwrap().current_retry_count == 0 {
            tokio::task::yield_now().await;
        }
        for next in [2, 3] {
            super::BatchGenerationRetryPersistencePlan::from_step_context(
                "chapter-cancel-3",
                None,
                &progress,
                next,
                3,
                "transient",
                super::BatchGenerationRetryPersistenceContract::Generic,
            )
            .persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
            .await
            .unwrap();
        }
        (
            read().await.unwrap().unwrap(),
            snapshot().await.unwrap().unwrap(),
        )
    };
    let queued = super::QueuedGeneration::for_test(id);
    let (outcome, updated) = tokio::join!(
        PreparedBatchGenerationStepExecution::start(
            &db,
            &queued,
            &session,
            "chapter-cancel-3",
            &progress
        ),
        tokio::time::timeout(std::time::Duration::from_secs(5), newer)
    );
    assert_eq!(outcome, BatchGenerationRuntimeDriverProgression::Stop);
    let (current, checkpoint) = updated.expect("retry checkpoint should be visible during backoff");
    assert_eq!(current.status, "running");
    assert_eq!(current.current_retry_count, 3);
    assert_eq!(read().await.unwrap(), Some(current));
    assert_eq!(snapshot().await.unwrap(), Some(checkpoint));
}

#[tokio::test]
async fn chapter_preparation_and_prerequisites_preserve_failure_and_retry_evidence() {
    use crate::services::chapters::test_support::{prerequisite_test_chapter, task_db};
    use sea_orm::IntoActiveModel;
    for (scenario, budget, message, checkpoint) in [
        ("load", 0, "加载章节失败:", "批量生成失败：加载章节异常"),
        (
            "missing",
            1,
            "章节 chapter-cancel-3 不存在",
            "批量生成失败：章节不存在",
        ),
        (
            "foreign",
            0,
            "章节 chapter-cancel-3 项目不匹配",
            "批量生成失败",
        ),
        (
            "blocked",
            1,
            "章节生成失败: 前置章节尚未完成: 2 章",
            "批量生成失败",
        ),
    ] {
        let db = task_db().await;
        let id = format!("prepare-{scenario}");
        let task = seed_cancel_runtime_owner_fixture(&db, &id, "user-1").await;
        let mut active: batch_generation_task::ActiveModel = task.clone().into();
        active.max_retries = Set(budget);
        // 准备阶段失败时，任务仍指向上一章。
        active.current_chapter_id = Set(Some("chapter-cancel-2".into()));
        active.update(&db).await.unwrap();
        let chapter_id = task.current_chapter_id.unwrap();
        if scenario != "load" {
            let backend = db.get_database_backend();
            db.execute(
                backend.build(&Schema::new(backend).create_table_from_entity(chapter::Entity)),
            )
            .await
            .unwrap();
        }
        if scenario == "foreign" || scenario == "blocked" {
            let mut chapter = prerequisite_test_chapter(3, None);
            chapter.id = chapter_id.clone();
            if scenario == "blocked" {
                chapter.project_id = task.project_id.clone();
                let mut previous = prerequisite_test_chapter(2, Some("  "));
                previous.project_id = task.project_id;
                previous.into_active_model().insert(&db).await.unwrap();
            }
            chapter.into_active_model().insert(&db).await.unwrap();
        }
        let session = preparation_session(task.user_id);
        let outcome = PreparedBatchGenerationStepExecution::start(
            &db,
            &super::QueuedGeneration::for_test(&id),
            &session,
            &chapter_id,
            &BatchGenerationStepProgress::new(1, 3),
        )
        .await;
        assert_eq!(outcome, BatchGenerationRuntimeDriverProgression::Stop);
        let saved = batch_generation_task::Entity::find_by_id(&id)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.status, "failed", "{scenario}");
        assert_eq!(saved.completed_chapters, 1);
        assert_eq!(saved.current_retry_count, budget);
        assert_eq!(saved.failed_chapters.as_array().unwrap().len(), 1);
        let error = saved.error_message.unwrap();
        assert!(error.contains(message), "{error}");
        let snapshot = super::load_chapter_generation_snapshot(&db, &id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            snapshot.workflow_runtime_state.unwrap()["last_message"],
            checkpoint
        );
    }
}

#[tokio::test]
async fn quality_gate_does_not_infer_exhausted_budget_from_missing_task() {
    let db = crate::services::chapters::test_support::task_db().await;
    let chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    let result =
        super::runtime_driver_owner::resolve_non_applied_generated_result_quality_gate_outcome(
            &db,
            "missing",
            0,
            &chapter,
            &BatchGenerationStepProgress::new(0, 1),
            &GeneratedChapterResult {
                content_applied: false,
                quality_gate_action: Some("auto_repair".into()),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        result,
        Some(BatchGenerationAttemptProgression::Driver(
            super::BatchGenerationRuntimeDriverProgression::Stop
        ))
    );
}

#[tokio::test]
async fn batch_analysis_rejects_late_generation_writes_without_commit() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_analysis_rejects_generation_writes(&db).await;
}

async fn assert_analysis_rejects_generation_writes(db: &DatabaseConnection) {
    use super::chapter_commit::STALE;
    use super::BatchGenerationRuntimePersistencePlan as Plan;
    use sea_orm::TransactionTrait;
    let task =
        seed_cancel_runtime_owner_fixture(db, "late-generation-writes", "user-generation").await;
    let attempt = attempt_for_task(&task);
    let mut chapter = crate::services::chapters::test_support::prerequisite_test_chapter(3, None);
    chapter.id = attempt.chapter_id.into();
    chapter.project_id = task.project_id.clone();
    let snapshot = || super::load_chapter_generation_snapshot(db, &task.id);
    for event in ["analysis_started", "analysis_retry", "analysis_completed"] {
        super::upsert_batch_generation_runtime_snapshot(db, &task.id, json!({"last_event":event}))
            .await
            .unwrap();
        let before = snapshot().await.unwrap();
        let txn = db.begin().await.unwrap();
        let body = attempt.guard(&txn, &chapter).await;
        txn.rollback().await.unwrap();
        let progress = super::runtime_snapshot_owner::persist_running_snapshot(
            db,
            &attempt,
            json!({"last_event":"selected_candidate"}),
        )
        .await;
        let start = Plan::chapter_started(&chapter, 1, 3, 0)
            .persist(db, &task.id)
            .await;
        assert_eq!(
            (body, progress, start),
            (Err(STALE.into()), Err(STALE.into()), Err(STALE.into())),
            "{event}"
        );
        assert_eq!(snapshot().await.unwrap(), before);
        assert_eq!(
            batch_generation_task::Entity::find_by_id(&task.id)
                .one(db)
                .await
                .unwrap()
                .as_ref(),
            Some(&task)
        );
    }
}

#[tokio::test]
async fn generic_generation_failure_cannot_take_over_chapter_or_analysis() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_generation_failure_ownership(&db).await;
}

async fn assert_generation_failure_ownership(db: &DatabaseConnection) {
    use super::chapter_commit::ChapterAttempt;
    use super::BatchGenerationGenericFailureRoutingPlan;
    let task =
        seed_cancel_runtime_owner_fixture(db, "generic-failure-ownership", "user-generic").await;
    let progress = BatchGenerationStepProgress::new(1, 3);
    let mut chapter = crate::services::chapters::test_support::prerequisite_test_chapter(3, None);
    let snapshot = || super::load_chapter_generation_snapshot(db, &task.id);
    for (chapter_id, event) in [
        ("chapter-cancel-2", "chapter_start"),
        ("chapter-cancel-3", "analysis_started"),
        ("chapter-cancel-3", "analysis_retry"),
        ("chapter-cancel-3", "analysis_completed"),
    ] {
        chapter.id = chapter_id.into();
        super::upsert_batch_generation_runtime_snapshot(db, &task.id, json!({"last_event":event}))
            .await
            .unwrap();
        let before = snapshot().await.unwrap();
        let attempt = ChapterAttempt::from_task(&task, chapter_id);
        for budget in [0, 1] {
            let plan = BatchGenerationGenericFailureRoutingPlan::from_step_error(
                &chapter,
                &progress,
                0,
                budget,
                BatchGenerationFailureKind::GenerationError,
                "late timeout",
            );
            let outcome = plan
                .persist_and_resolve(db, &attempt, Some(attempt.chapter_id))
                .await;
            assert_eq!(
                outcome,
                BatchGenerationAttemptProgression::Driver(
                    BatchGenerationRuntimeDriverProgression::Stop
                )
            );
            assert_eq!(
                snapshot().await.unwrap(),
                before,
                "{chapter_id} {event} {budget}"
            );
            assert_eq!(
                batch_generation_task::Entity::find_by_id(&task.id)
                    .one(db)
                    .await
                    .unwrap()
                    .as_ref(),
                Some(&task)
            );
        }
    }
}

#[tokio::test]
async fn batch_quality_retry_without_commit_cannot_take_over_another_chapter() {
    let (db, task) = analysis_task_db().await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let mut late = retry_plan_for_running_task();
    late.current_chapter_id = "chapter-cancel-2".into();
    let patch = json!({"phase": "repair_pending"});
    assert_eq!(
        late.persist(&db, &task.id, RetryCause::Quality(patch.clone()))
            .await,
        Err(super::chapter_commit::STALE.into())
    );
    assert_eq!(snapshot().await.unwrap(), before);
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(&db)
            .await
            .unwrap()
            .as_ref(),
        Some(&task)
    );

    // 未应用候选没有正文凭据，当前章仍然可以在分析前重试。
    retry_plan_for_running_task()
        .persist(&db, &task.id, RetryCause::Quality(patch))
        .await
        .unwrap();
    let state = snapshot()
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(state["last_event"], "chapter_retry");
    assert_eq!(state["current_retry_count"], 1);
}

#[tokio::test]
async fn batch_quality_retry_and_success_cannot_interrupt_active_analysis() {
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, chapter, child) = seed_analysis_result(&db, 0).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    for event in ["analysis_started", "analysis_retry"] {
        if event == "analysis_retry" {
            let super::BatchGenerationAnalysisRoutingPlan::Retry { retry_snapshot, .. } =
                super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
                    3,
                    "timeout".into(),
                    0,
                )
            else {
                panic!("expected analysis retry")
            };
            attempt_for_task(&task)
                .persist_analysis_retry(&db, &analysis_key(Some(&child.id), 0), retry_snapshot)
                .await
                .unwrap();
        }
        let before = snapshot().await.unwrap().unwrap();
        assert_eq!(
            before.workflow_runtime_state.as_ref().unwrap()["last_event"],
            event
        );
        let retry = retry_plan_for_running_task()
            .persist(
                &db,
                &task.id,
                RetryCause::Quality(json!({"phase": "repair_pending"})),
            )
            .await;
        let success =
            super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&chapter, 2, 3, 0)
                .persist(&db, &task.id)
                .await;
        assert_eq!(retry, Err(super::chapter_commit::STALE.into()));
        assert_eq!(success, Err(super::chapter_commit::STALE.into()));
        assert_eq!(snapshot().await.unwrap().unwrap(), before);
        assert_eq!(
            batch_generation_task::Entity::find_by_id(&task.id)
                .one(&db)
                .await
                .unwrap()
                .as_ref(),
            Some(&task)
        );
    }
}

#[tokio::test]
async fn edited_batch_chapter_cannot_be_acknowledged_or_retried() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_edited_batch_chapter_is_preserved(&db).await;
}

async fn assert_edited_batch_chapter_is_preserved(db: &DatabaseConnection) {
    use crate::services::chapters::content_digest::chapter_content_digest;
    use sea_orm::IntoActiveModel;

    let backend = db.get_database_backend();
    db.execute(backend.build(&Schema::new(backend).create_table_from_entity(chapter::Entity)))
        .await
        .unwrap();
    db.execute(
        backend
            .build(&Schema::new(backend).create_table_from_entity(crate::models::project::Entity)),
    )
    .await
    .unwrap();
    let id = "edited-during-analysis";
    let task = seed_cancel_runtime_owner_fixture(db, id, "user-1").await;
    insert_batch_project(db, &task).await;
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("用户编辑"));
    chapter.id = "chapter-cancel-3".into();
    chapter.project_id = "project-cancel-db-smoke".into();
    chapter
        .clone()
        .into_active_model()
        .insert(db)
        .await
        .unwrap();
    let commit =
        json!({"chapter_id":chapter.id,"digest":chapter_content_digest("生成正文"),"applied":true});
    super::upsert_batch_generation_runtime_snapshot(
        db,
        id,
        json!({super::chapter_commit::KEY:commit}),
    )
    .await
    .unwrap();

    let success =
        super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&chapter, 2, 3, 0);
    let retry = retry_plan_for_running_task();
    let rejected = retry
        .persist(
            db,
            id,
            RetryCause::Quality(json!({"phase":"repair_pending"})),
        )
        .await;
    let finished = success.clone().persist(db, id).await;
    assert_eq!(
        (rejected, finished),
        (
            Err(super::chapter_commit::CHANGED.into()),
            Err(super::chapter_commit::CHANGED.into())
        )
    );
    let task = batch_generation_task::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((task.completed_chapters, task.current_retry_count), (1, 0));
    let state = super::load_chapter_generation_snapshot(db, id)
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(state[super::chapter_commit::KEY], commit);

    for (task_id, quality) in [
        ("edited-before-success", None),
        (
            "edited-before-retry",
            Some(json!({
                "active_story_repair_payload": {"quality_gate_decision":"auto_repair", "phase":"repair_pending"}
            })),
        ),
    ] {
        seed_cancel_runtime_owner_fixture(db, task_id, "user-1").await;
        super::upsert_batch_generation_runtime_snapshot(
            db,
            task_id,
            json!({super::chapter_commit::KEY:commit}),
        )
        .await
        .unwrap();
        let result = BatchGenerationPostAnalysisTerminalPlan::on_success(
            &chapter,
            &BatchGenerationStepProgress::new(1, 3),
            quality,
        )
        .execute(db, task_id, 0)
        .await;
        assert_eq!(
            result,
            BatchGenerationAttemptProgression::Driver(
                super::BatchGenerationRuntimeDriverProgression::Stop
            )
        );
        let failed = batch_generation_task::Entity::find_by_id(task_id)
            .one(db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(failed.status, "failed");
        assert!(failed
            .error_message
            .unwrap()
            .contains(super::chapter_commit::CHANGED));
        assert_eq!(
            (failed.completed_chapters, failed.current_retry_count),
            (1, 0)
        );
        let state = super::load_chapter_generation_snapshot(db, task_id)
            .await
            .unwrap()
            .unwrap()
            .workflow_runtime_state
            .unwrap();
        assert_eq!(state[super::chapter_commit::KEY], commit);
    }
    assert_eq!(
        chapter::Entity::find_by_id(&chapter.id)
            .one(db)
            .await
            .unwrap()
            .unwrap()
            .content,
        chapter.content
    );
    // 正文与凭据一致时，成功事务仍应清除凭据并推进到下一章。
    let mut active = chapter.into_active_model();
    active.content = Set(Some("生成正文".into()));
    active.update(db).await.unwrap();
    success.persist(db, id).await.unwrap();
    let state = super::load_chapter_generation_snapshot(db, id)
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert!(state[super::chapter_commit::KEY].is_null());
    assert_eq!(state["batch_last_completed_chapter_id"], "chapter-cancel-3");
}

#[tokio::test]
async fn superseded_analysis_cannot_publish_progress() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_superseded_analysis_rejected(&db).await;
}

async fn assert_superseded_analysis_rejected(db: &DatabaseConnection) {
    let id = "analysis-replaced";
    let task = seed_cancel_runtime_owner_fixture(db, id, "user-1").await;
    let attempt = attempt_for_task(&task);
    let publish = || {
        super::runtime_snapshot_owner::persist_running_snapshot(
            db,
            &attempt,
            json!({"last_event":"analysis_completed"}),
        )
    };
    publish().await.unwrap();
    retry_plan_for_running_task()
        .persist(
            db,
            id,
            RetryCause::Quality(json!({"phase":"repair_pending"})),
        )
        .await
        .unwrap();
    let before = super::load_chapter_generation_snapshot(db, id)
        .await
        .unwrap();
    assert!(publish().await.is_err());
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = attempt.chapter_id.into();
    let progress = BatchGenerationStepProgress::new(1, 3);
    for late in [
        BatchGenerationPostAnalysisTerminalPlan::on_failure(
            &chapter,
            &progress,
            "late".into(),
            analysis_key(None, 2),
        ),
        BatchGenerationPostAnalysisTerminalPlan::on_success(&chapter, &progress, None),
    ] {
        late.execute(db, id, 0).await;
        let latest = batch_generation_task::Entity::find_by_id(id)
            .one(db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(latest.status, "running");
        assert_eq!(
            (latest.completed_chapters, latest.current_retry_count),
            (1, 1)
        );
    }
    assert_eq!(
        super::load_chapter_generation_snapshot(db, id)
            .await
            .unwrap(),
        before
    );
}

#[tokio::test]
async fn batch_rejects_late_steps_within_the_same_run() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_late_steps_rejected(&db).await;
}

async fn assert_late_steps_rejected(db: &DatabaseConnection) {
    use super::BatchGenerationRuntimePersistencePlan as Plan;
    let id = "same-run-late-steps";
    let task_row = seed_cancel_runtime_owner_fixture(db, id, "user-1").await;
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = "chapter-cancel-3".into();
    chapter.project_id = "project-cancel-db-smoke".into();
    let success = Plan::chapter_succeeded(&chapter, 2, 3, 1);
    let start = Plan::chapter_started(&chapter, 1, 3, 0);
    retry_plan_for_running_task()
        .persist(db, id, RetryCause::Generation(Some("chapter-cancel-3")))
        .await
        .unwrap();
    assert_eq!(
        start.clone().persist(db, id).await,
        Err(super::chapter_commit::STALE.into())
    );
    Plan::chapter_started(&chapter, 1, 3, 1)
        .persist(db, id)
        .await
        .unwrap();
    let late_failure = BatchGenerationPostAnalysisTerminalPlan::on_failure(
        &chapter,
        &BatchGenerationStepProgress::new(1, 3),
        "late analysis".into(),
        analysis_key(None, 2),
    );
    success.clone().persist(db, id).await.unwrap();
    chapter.id = "chapter-cancel-4".into();
    chapter.chapter_number = 4;
    Plan::chapter_started(&chapter, 2, 3, 0)
        .persist(db, id)
        .await
        .unwrap();
    let task = || batch_generation_task::Entity::find_by_id(id).one(db);
    let snapshot = || super::load_chapter_generation_snapshot(db, id);
    let before = (task().await.unwrap(), snapshot().await.unwrap());
    for stale in [success, start, Plan::chapter_succeeded(&chapter, 2, 3, 0)] {
        assert_eq!(
            stale.persist(db, id).await,
            Err(super::chapter_commit::STALE.into())
        );
    }
    assert!(super::runtime_snapshot_owner::persist_running_snapshot(
        db,
        &attempt_for_task(&task_row),
        json!({"last_event":"analysis_completed"})
    )
    .await
    .is_err());
    late_failure.execute(db, id, 0).await;
    assert_eq!((task().await.unwrap(), snapshot().await.unwrap()), before);
    Plan::chapter_succeeded(&chapter, 3, 3, 0)
        .persist(db, id)
        .await
        .unwrap();
    assert_eq!(task().await.unwrap().unwrap().status, "completed");
}

#[tokio::test]
async fn model_wait_refreshes_activity_until_analysis_retry_takes_over() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_model_activity(&db).await;
}

async fn assert_model_activity(db: &DatabaseConnection) {
    use crate::services::chapters::batch_generation::read_context::task_recovery_owner::{
        recover_generation_task_if_needed_with_snapshot,
        resolve_generation_task_auto_recovery_error_with_snapshot,
    };
    use tokio::time::{sleep, timeout, Duration};
    let id = "model-activity";
    let task = seed_cancel_runtime_owner_fixture(db, id, "user-1").await;
    let (task, old) = expire_batch_activity(db, task).await;
    let snapshot = || super::load_chapter_generation_snapshot(db, id);
    let now = chrono::Utc::now().naive_utc();
    assert!(
        resolve_generation_task_auto_recovery_error_with_snapshot(&task, Some(&old), now).is_some()
    );

    let attempt = attempt_for_task(&task);
    let model = async {
        let fresh = loop {
            let saved = snapshot().await.unwrap().unwrap();
            if saved.updated_at > old.updated_at {
                break saved;
            }
            sleep(Duration::from_millis(50)).await;
        };
        let mut expected = old.clone();
        expected.updated_at = fresh.updated_at;
        assert_eq!(fresh, expected, "心跳只能刷新快照时间");
        // 读者拿到的是心跳前的超时样本，加锁后必须重新判断。
        let (state, recovered) =
            recover_generation_task_if_needed_with_snapshot(db, task.clone(), Some(old.clone()))
                .await
                .unwrap();
        assert!(!recovered);
        assert_eq!(state.task(), &task);
        assert_eq!(state.snapshot(), Some(&fresh));
        seed_direct_analysis_checkpoint(db, &task, 0).await;
        std::future::pending::<Result<(), String>>().await
    };
    let wait =
        GenerationAttempt::Batch(&attempt).wait_while_current(db, model, Some(Duration::ZERO));
    assert_eq!(
        timeout(Duration::from_secs(12), wait).await.unwrap(),
        Err(super::chapter_commit::STALE.into())
    );

    // 父任务行不变，旧分析也必须停止续期。
    let key = analysis_key(None, 0);
    let analysis = attempt.for_analysis(&key);
    let mut next = None;
    let wait = GenerationAttempt::Batch(&analysis).wait_while_current(
        db,
        async {
            seed_direct_analysis_checkpoint(db, &task, 1).await;
            next = snapshot().await.unwrap();
            std::future::pending::<Result<(), String>>().await
        },
        Some(Duration::ZERO),
    );
    assert_eq!(
        timeout(Duration::from_secs(8), wait).await.unwrap(),
        Err(super::chapter_commit::STALE.into())
    );
    assert_eq!(snapshot().await.unwrap(), next);
}

#[tokio::test]
async fn model_wait_preserves_missing_evidence_and_newer_timestamps() {
    use tokio::time::{sleep, Duration};
    let now = chrono::Utc::now().naive_utc();
    let check = |started_at, snapshot: Option<batch_generation_snapshot::Model>| async move {
        let db = crate::services::chapters::test_support::task_db().await;
        let mut task = build_task("running");
        task.started_at = started_at;
        let task = batch_generation_task::ActiveModel::from(task)
            .insert(&db)
            .await
            .unwrap();
        if let Some(row) = snapshot {
            batch_generation_snapshot::ActiveModel::from(row)
                .insert(&db)
                .await
                .unwrap();
        }
        let read = || super::load_chapter_generation_snapshot(&db, &task.id);
        let before = read().await.unwrap();
        let attempt = attempt_for_task(&task);
        GenerationAttempt::Batch(&attempt)
            .wait_while_current(
                &db,
                async {
                    sleep(Duration::from_secs(3)).await;
                    Ok(())
                },
                Some(Duration::ZERO),
            )
            .await
            .unwrap();
        assert_eq!(read().await.unwrap(), before);
    };
    let legacy = build_snapshot(None, None, None);
    let mut future = legacy.clone();
    future.updated_at = Some(now + chrono::Duration::hours(1));
    tokio::join!(
        check(None, Some(legacy)),
        check(Some(now), None),
        check(Some(now), Some(future)),
    );
}

#[tokio::test]
async fn model_wait_heartbeat_failure_does_not_restart_or_cancel_the_request() {
    use tokio::time::{sleep, Duration};
    let db = crate::services::chapters::test_support::task_db().await;
    let task = seed_cancel_runtime_owner_fixture(&db, "heartbeat-error", "user-1").await;
    let attempt = attempt_for_task(&task);
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    db.execute_unprepared(
        "CREATE TRIGGER reject_activity BEFORE UPDATE ON batch_generation_snapshots
         BEGIN SELECT RAISE(ABORT, 'heartbeat rejected'); END",
    )
    .await
    .unwrap();
    let result = GenerationAttempt::Batch(&attempt)
        .wait_while_current(
            &db,
            async {
                sleep(Duration::from_secs(3)).await;
                Ok(42)
            },
            Some(Duration::ZERO),
        )
        .await;
    assert_eq!(result, Ok(42));
    assert_eq!(snapshot().await.unwrap(), before);
}

#[tokio::test]
async fn model_wait_stops_when_the_linked_analysis_expires() {
    use crate::services::chapters::analysis::analyze::{
        apply_analysis_task_state_by_id, AnalysisTaskStage,
    };
    use tokio::time::{timeout, Duration};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, _, child) = seed_analysis_result(&db, 1).await;
    let key = analysis_key(Some(&child.id), plan.analysis_retry_count);
    let attempt = attempt_for_task(&task).for_analysis(&key);
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let generation = GenerationAttempt::Batch(&attempt);
    let wait = generation.wait_while_current(
        &db,
        async {
            apply_analysis_task_state_by_id(
                &db,
                (&child).into(),
                AnalysisTaskStage::Failed(child.started_at.unwrap()),
                Some("timeout".into()),
                chrono::Utc::now().naive_utc(),
            )
            .await
            .unwrap()
            .unwrap();
            std::future::pending::<Result<(), String>>().await
        },
        Some(Duration::ZERO),
    );
    let changed = Err(AnalysisTaskStage::STATE_CHANGED_ERROR.to_owned());
    assert_eq!(
        timeout(Duration::from_secs(8), wait).await.unwrap(),
        changed
    );
    assert_eq!(
        generation
            .wait_for_model::<()>(&db, async {
                panic!("已超时的子任务不能启动模型")
            })
            .await,
        changed
    );
    assert_eq!(snapshot().await.unwrap(), before);
}

#[tokio::test]
async fn model_wait_checks_the_snapshot_before_starting() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_model_wait_checks_snapshot(&db).await;
}

async fn assert_model_wait_checks_snapshot(db: &DatabaseConnection) {
    use super::chapter_commit::{KEY, STALE};
    let task = seed_cancel_runtime_owner_fixture(db, "model-phase", "user-1").await;
    let attempt = attempt_for_task(&task);
    let key = analysis_key(None, 1);
    let current = attempt.for_analysis(&key);
    seed_direct_analysis_checkpoint(db, &task, 1).await;
    let snapshot = || super::load_chapter_generation_snapshot(db, &task.id);
    let before = snapshot().await.unwrap();
    let old = analysis_key(None, 0);
    let other = analysis_key(Some("other"), 1);
    for stale in [
        &attempt,
        &attempt.for_analysis(&old),
        &attempt.for_analysis(&other),
    ] {
        assert_eq!(
            GenerationAttempt::Batch(stale)
                .wait_for_model::<()>(db, async { panic!("过期阶段不应调用模型") })
                .await,
            Err(STALE.into())
        );
    }
    assert_eq!(
        GenerationAttempt::Batch(&current)
            .wait_for_model(db, async { Ok(42) })
            .await,
        Ok(42)
    );
    assert_eq!(snapshot().await.unwrap(), before);

    super::upsert_batch_generation_runtime_snapshot(
        db,
        &task.id,
        json!({(KEY): {"analysis":{"id":"saved","published":false}}}),
    )
    .await
    .unwrap();
    assert_eq!(
        GenerationAttempt::Batch(&current)
            .wait_for_model::<()>(db, async {
                panic!("已有分析结果不应再调用模型")
            })
            .await,
        Err(STALE.into())
    );
}

#[tokio::test]
async fn model_wait_distinguishes_read_failure_from_supersession() {
    use sea_orm::ConnectionTrait;
    use tokio::time::{sleep, Duration};

    let db = crate::services::chapters::test_support::task_db().await;
    let task = seed_cancel_runtime_owner_fixture(&db, "model-read-error", "user-1").await;
    let attempt = attempt_for_task(&task);
    let generation = GenerationAttempt::Batch(&attempt);
    let result = generation
        .wait_for_model(&db, async {
            // 在隔离的 SQLite 表中让启动时间暂时无法解码，跨过一次复查。
            db.execute_unprepared("UPDATE batch_generation_tasks SET started_at = 'invalid'")
                .await
                .unwrap();
            assert!(batch_generation_task::Entity::find_by_id(&task.id)
                .one(&db)
                .await
                .is_err());
            sleep(Duration::from_secs(3)).await;
            Ok(42)
        })
        .await;
    assert_eq!(result, Ok(42));
    let error = generation
        .wait_for_model::<()>(&db, async { panic!("读取失败不能启动模型") })
        .await
        .unwrap_err();
    assert_ne!(error, super::chapter_commit::STALE);
    assert_eq!(
        GenerationAttempt::Direct
            .wait_for_model(&db, async { Ok(7) })
            .await,
        Ok(7)
    );
}

#[tokio::test]
async fn cross_process_cancel_and_reclaim_fences_the_previous_run() {
    use super::BatchGenerationRuntimePersistencePlan as Plan;
    use std::{env, process};
    const CHILD: &str = "MUMU_BATCH_TAKEOVER_CHILD";
    let id = "cross-process-batch";
    let mut chapter = crate::services::chapters::test_support::prerequisite_test_chapter(3, None);
    chapter.id = "chapter-cancel-3".into();
    chapter.project_id = "project-cancel-db-smoke".into();
    if env::var_os(CHILD).is_some() {
        let db = Database::connect("sqlite://batch.db?mode=rw")
            .await
            .unwrap();
        super::cancel_owned_batch_generation_runtime_command(&db, id, "user-1")
            .await
            .unwrap();
        let cancelled = batch_generation_task::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(cancelled.status, "cancelled");
        let snapshot = super::load_chapter_generation_snapshot(&db, id)
            .await
            .unwrap()
            .unwrap();
        let command = ResumeBatchGenerationCommandState::from_task(&cancelled);
        let reset = super::BatchGenerationResumeResetPersistencePlan::from_resume_task_with_existing_runtime_state(
            &command,
            None,
            snapshot.workflow_runtime_state,
        );
        let queued = reset.persist(&db).await.unwrap();
        let _registration = Plan::claim(&db, &queued, "user-1", 2).await.unwrap();
        Plan::chapter_started(&chapter, 0, 2, 0)
            .persist(&db, id)
            .await
            .unwrap();
        return;
    }

    let dir = env::temp_dir().join(format!("mumu-takeover-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let file = dir.join("batch.db");
    let db = Database::connect(format!("sqlite://{}?mode=rwc", file.display()))
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    let mut active: batch_generation_task::ActiveModel = task.into();
    active.chapter_ids = Set(json!(["chapter-cancel-3", "chapter-cancel-4"]));
    active.start_chapter_number = Set(3);
    active.chapter_count = Set(2);
    active.total_chapters = Set(2);
    active.completed_chapters = Set(0);
    let old = active.update(&db).await.unwrap();
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, id);
    let attempt = attempt_for_task(&old);
    let wait = GenerationAttempt::Batch(&attempt).wait_for_model(&db, async {
        let output = process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .current_dir(&dir)
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        std::future::pending::<Result<(), String>>().await
    });
    let backoff = GenerationAttempt::Batch(&attempt).wait_for_backoff(&db, 10);
    let (result, retry) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(wait, backoff)
    })
    .await
    .unwrap();
    assert_eq!(result.unwrap_err(), super::chapter_commit::STALE);
    assert_eq!(retry.unwrap_err(), super::chapter_commit::STALE);
    // 两进程不共享令牌，且两轮章节、进度、重试都相同，只能靠启动时间拒绝迟到写入。
    assert!(!registration.token().is_cancelled());
    let task = || batch_generation_task::Entity::find_by_id(id).one(&db);
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    let current = task().await.unwrap().unwrap();
    let before = snapshot().await.unwrap().unwrap();
    assert_eq!(current.status, "running");
    assert_ne!(current.started_at, old.started_at);
    assert_eq!(current.current_chapter_id, old.current_chapter_id);
    assert_eq!(current.completed_chapters, old.completed_chapters);
    assert_eq!(current.current_retry_count, old.current_retry_count);
    super::chapter_commit::RUN_STARTED_AT
        .scope(old.started_at.unwrap(), async {
            assert!(super::runtime_snapshot_owner::persist_running_snapshot(
                &db,
                &attempt_for_task(&old),
                json!({"progress":99})
            )
            .await
            .is_err());
            let retry = super::BatchGenerationRetryPersistencePlan::new(
                &chapter,
                &BatchGenerationStepProgress::new(0, 2),
                1,
                3,
                "late",
                super::BatchGenerationRetryPersistenceContract::Generic,
            );
            assert!(retry
                .persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
                .await
                .is_err());
            assert!(Plan::chapter_succeeded(&chapter, 1, 2, 0)
                .persist(&db, id)
                .await
                .is_err());
            assert!(prepare_batch_generation_cancel_persistence_plan(&old)
                .unwrap()
                .persist(db.begin().await.unwrap())
                .await
                .is_err());
        })
        .await;
    assert_eq!(task().await.unwrap(), Some(current));
    assert_eq!(snapshot().await.unwrap(), Some(before));
    db.close().await.unwrap();
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[tokio::test]
async fn stale_batch_run_cannot_update_retry_progress_or_terminal_state() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "stale-batch-run";
    seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    let current = batch_generation_task::Entity::find_by_id(id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let old = current.started_at.unwrap() - chrono::Duration::seconds(1);
    super::chapter_commit::RUN_STARTED_AT
        .scope(old, async {
            assert!(retry_plan_for_running_task()
                .persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
                .await
                .is_err());
            assert!(super::runtime_snapshot_owner::persist_running_snapshot(
                &db,
                &attempt_for_task(&current),
                json!({"progress":99})
            )
            .await
            .is_err());
            assert!(
                super::BatchGenerationRuntimePersistencePlan::cancelled(1, 3)
                    .persist(&db, id)
                    .await
                    .is_err()
            );
        })
        .await;
    assert_eq!(
        batch_generation_task::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap()
            .unwrap(),
        current
    );
}

#[tokio::test]
async fn retry_rolls_back_on_snapshot_failure_and_rejects_duplicate_attempts() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "retry-atomic";
    seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    let plan = retry_plan_for_running_task();
    db.execute_unprepared("CREATE TRIGGER fail_retry BEFORE UPDATE ON batch_generation_snapshots BEGIN SELECT RAISE(ABORT, 'retry rejected'); END").await.unwrap();
    assert!(plan
        .persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
        .await
        .unwrap_err()
        .contains("retry rejected"));
    let task = || batch_generation_task::Entity::find_by_id(id).one(&db);
    assert_eq!(task().await.unwrap().unwrap().current_retry_count, 0);
    db.execute_unprepared("DROP TRIGGER fail_retry")
        .await
        .unwrap();
    plan.persist(
        &db,
        id,
        RetryCause::Quality(json!({"quality_gate_decision":"auto_repair"})),
    )
    .await
    .unwrap();
    assert_eq!(task().await.unwrap().unwrap().current_retry_count, 1);
    assert!(plan
        .persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
        .await
        .is_err());
    let snapshot = batch_generation_snapshot::Entity::find()
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let state = snapshot.workflow_runtime_state.unwrap();
    assert_eq!(state["last_event"], "chapter_retry");
    assert_eq!(state["quality_gate_decision"], "auto_repair");
}

#[tokio::test]
async fn should_persist_db_backed_cancelled_batch_generation_from_runtime_command_owner() {
    let db = crate::services::chapters::test_support::task_db().await;
    let batch_id = "batch-cancel-db-success";
    let user_id = "user-cancel-db-success";
    seed_cancel_runtime_owner_fixture(&db, batch_id, user_id).await;
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, batch_id);
    let token = registration.token();

    let payload = super::cancel_owned_batch_generation_runtime_command(&db, batch_id, user_id)
        .await
        .expect("db-backed cancel payload");
    let updated_task = batch_generation_task::Entity::find_by_id(batch_id)
        .one(&db)
        .await
        .expect("load cancelled task")
        .expect("cancelled task exists");
    let updated_snapshot = batch_generation_snapshot::Entity::find()
        .filter(batch_generation_snapshot::Column::BatchTaskId.eq(batch_id))
        .one(&db)
        .await
        .expect("load cancelled snapshot")
        .expect("cancelled snapshot exists");
    let runtime_state = updated_snapshot
        .workflow_runtime_state
        .expect("cancelled runtime state");

    assert_eq!(payload["batch_id"], batch_id);
    assert_eq!(payload["status"], "cancelled");
    assert_eq!(payload["message"], "Batch generation cancelled");
    assert_eq!(payload["checkpoint"]["phase"], "cancelled");
    assert_eq!(payload["checkpoint"]["status"], "cancelled");
    assert_eq!(payload["checkpoint"]["progress"], 100);
    assert_eq!(
        payload["candidate_gateway"]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["mode"],
        "cancel-db-smoke"
    );
    assert_eq!(payload["terminal_reason"], "cancelled");
    assert_eq!(payload["can_resume"], true);

    assert_eq!(updated_task.status, "cancelled");
    assert!(updated_task.completed_at.is_some());
    assert_eq!(runtime_state["phase"], "cancelled");
    assert_eq!(runtime_state["status"], "cancelled");
    assert_eq!(runtime_state["progress"], 100);
    assert_eq!(runtime_state["last_event"], "cancelled");
    assert_eq!(runtime_state["last_message"], "批量生成已取消");
    assert_eq!(
        runtime_state["candidate_gateway"]["rollback_boundary"],
        "python_candidate_executor_fallback"
    );
    assert_eq!(
        runtime_state["active_story_repair_payload"]["mode"],
        "cancel-db-smoke"
    );
    assert!(token.is_cancelled());

    for (label, late_plan) in [
        (
            "preparing",
            super::BatchGenerationRuntimePersistencePlan::preparing(3),
        ),
        (
            "cancelled",
            super::BatchGenerationRuntimePersistencePlan::cancelled(1, 3),
        ),
        (
            "failed",
            super::BatchGenerationRuntimePersistencePlan::failed(
                super::BatchGenerationFailedChapterContext::new(
                    Some("chapter-cancel-3"),
                    Some(3),
                    Some("late chapter"),
                    super::BatchGenerationStepProgress::new(1, 3),
                    2,
                ),
                BatchGenerationFailureKind::GenerationError,
                "late failure entry".to_string(),
                "late failure".to_string(),
            ),
        ),
    ] {
        let error = late_plan
            .persist(&db, batch_id)
            .await
            .expect_err("cancelled task must reject late runtime persistence");
        assert!(
            error.contains("rejected by terminal task status"),
            "{label} late write returned unexpected error: {error}"
        );
    }

    assert!(retry_plan_for_running_task()
        .persist(
            &db,
            batch_id,
            RetryCause::Generation(Some("chapter-cancel-3"))
        )
        .await
        .is_err());
    let task_after_late_writes = batch_generation_task::Entity::find_by_id(batch_id)
        .one(&db)
        .await
        .expect("load task after late writes")
        .expect("task exists after late writes");
    let snapshot_after_late_writes = batch_generation_snapshot::Entity::find()
        .filter(batch_generation_snapshot::Column::BatchTaskId.eq(batch_id))
        .one(&db)
        .await
        .expect("load snapshot after late writes")
        .expect("snapshot exists after late writes");
    assert_eq!(task_after_late_writes.status, "cancelled");
    assert_eq!(
        snapshot_after_late_writes.workflow_runtime_state,
        Some(runtime_state)
    );
    registration.cleanup();
}

#[tokio::test]
async fn cancel_keeps_newer_analysis_and_rejects_a_restarted_run() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_cancel_preserves_progress(&db).await;
}

async fn assert_cancel_preserves_progress(db: &DatabaseConnection) {
    use super::chapter_commit::KEY;
    let id = "cancel-analysis";
    let task = seed_cancel_runtime_owner_fixture(db, id, "user-cancel-analysis").await;
    let snapshot = || super::load_chapter_generation_snapshot(db, id);
    let commit = json!({"chapter_id":"chapter-cancel-3","applied":true,"digest":"v1"});
    super::upsert_batch_generation_runtime_snapshot(db, id, json!({(KEY):commit}))
        .await
        .unwrap();
    let cancel = prepare_batch_generation_cancel_persistence_plan(&task).unwrap();
    let mut linked = commit;
    linked["analysis"] =
        json!({"id":"own-analysis","published":true,"retry_count":1,"project_id":task.project_id});
    super::runtime_snapshot_owner::persist_running_snapshot(
        db, &attempt_for_task(&task),
        json!({(KEY):linked,"latest_quality_metrics":{"overall_score":7.5},"active_story_repair_payload":{"mode":"updated"}}),
    ).await.unwrap();
    let payload = cancel.persist(db.begin().await.unwrap()).await.unwrap();
    let saved = snapshot().await.unwrap().unwrap();
    let state = saved.workflow_runtime_state.as_ref().unwrap();
    assert_eq!(state[KEY], linked);
    assert_eq!(state["last_event"], "cancelled");
    assert_eq!(payload["latest_quality_metrics"]["overall_score"], 7.5);
    assert_eq!(payload["active_story_repair_payload"]["mode"], "updated");

    let task =
        seed_cancel_runtime_owner_fixture(db, "cancel-progress", "user-cancel-analysis").await;
    let cancel = prepare_batch_generation_cancel_persistence_plan(&task).unwrap();
    let mut active: batch_generation_task::ActiveModel = task.clone().into();
    active.completed_chapters = Set(2);
    active.update(db).await.unwrap();
    let payload = cancel.persist(db.begin().await.unwrap()).await.unwrap();
    assert_eq!(payload["completed_chapters"], 2);
    assert_eq!(payload["checkpoint"]["completed"], 2);
    let saved = super::load_chapter_generation_snapshot(db, &task.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.workflow_runtime_state.unwrap()["completed"], 2);

    let task =
        seed_cancel_runtime_owner_fixture(db, "cancel-restarted", "user-cancel-analysis").await;
    let old = prepare_batch_generation_cancel_persistence_plan(&task).unwrap();
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, &task.id);
    let mut active: batch_generation_task::ActiveModel = task.clone().into();
    active.started_at = Set(Some(
        task.started_at.unwrap() + chrono::Duration::seconds(1),
    ));
    let restarted = active.update(db).await.unwrap();
    assert!(old.persist(db.begin().await.unwrap()).await.is_err());
    assert!(!registration.token().is_cancelled());
    registration.cleanup();
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(db)
            .await
            .unwrap(),
        Some(restarted)
    );

    // 旧记录可能没有启动时间。运行中的空值不能匹配新轮次，排队中的取消仍能跟随首次领取。
    for status in ["running", "pending"] {
        let id = format!("cancel-no-start-{status}");
        let task = seed_cancel_runtime_owner_fixture(db, &id, "user-cancel-analysis").await;
        let mut active: batch_generation_task::ActiveModel = task.into();
        active.status = Set(status.into());
        active.started_at = Set(None);
        let original = active.update(db).await.unwrap();
        let cancel = prepare_batch_generation_cancel_persistence_plan(&original).unwrap();
        let mut next: batch_generation_task::ActiveModel = original.clone().into();
        next.status = Set("running".into());
        next.started_at = Set(Some(chrono::Utc::now().naive_utc()));
        next.update(db).await.unwrap();
        assert_eq!(
            cancel.persist(db.begin().await.unwrap()).await.is_ok(),
            status == "pending"
        );
        let saved = batch_generation_task::Entity::find_by_id(&id)
            .one(db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            saved.status,
            if status == "pending" {
                "cancelled"
            } else {
                "running"
            }
        );
    }
}

#[tokio::test]
async fn pending_task_has_one_cancellable_executor() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_exclusive_claim(&db, "sqlite-claim").await;
}

async fn assert_exclusive_claim(db: &DatabaseConnection, id: &str) {
    use super::BatchGenerationRuntimePersistencePlan as Plan;
    let mut task = build_task("pending");
    task.id = id.into();
    task.user_id = "user-claim".into();
    task.chapter_ids = json!(["chapter-1", "chapter-2", "chapter-3"]);
    task.chapter_count = 3;
    task.total_chapters = 3;
    task.current_chapter_id = None;
    task.current_chapter_number = None;
    let (old, queued) =
        crate::services::chapters::test_support::requeue_before_claim(db, task).await;
    let pending = batch_generation_task::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(db, id);
    let before = snapshot().await.unwrap();
    let registry = global_cooperative_cancellation_registry();
    let scope = CooperativeCancellationScope::BatchGeneration;
    assert!(matches!(
        super::cancel_owned_batch_generation_runtime_command(db, id, "other-user").await,
        Err(super::CancelBatchGenerationTaskCommandError::Task(
            crate::services::chapters::batch_generation::read_context::LoadOwnedBatchGenerationTaskError::TaskNotFound
        ))
    ));
    assert!(Plan::preparing(3).persist(db, id).await.is_err());
    assert!(Plan::claim(db, &queued, "other-user", 3).await.is_err());
    assert!(
        Plan::claim(db, &old, "user-claim", 3).await.is_err(),
        "old batch dispatch claimed a requeued task"
    );
    assert_eq!(snapshot().await.unwrap(), before);
    assert!(registry.current_token(scope, id).is_none());
    assert_eq!(
        batch_generation_task::Entity::find_by_id(id)
            .one(db)
            .await
            .unwrap(),
        Some(pending)
    );

    let (one, two) = tokio::join!(
        Plan::claim(db, &queued, "user-claim", 3),
        Plan::claim(db, &queued, "user-claim", 3)
    );
    assert_ne!(one.is_ok(), two.is_ok());
    let registration = one.or(two).unwrap();
    let task = batch_generation_task::Entity::find_by_id(id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, "running");
    let running = snapshot().await.unwrap();
    assert!(Plan::claim(db, &old, "user-claim", 3).await.is_err());
    assert_eq!(snapshot().await.unwrap(), running);
    assert!(!registration.token().is_cancelled());
    super::cancel_owned_batch_generation_runtime_command(db, id, "user-claim")
        .await
        .unwrap();
    assert!(registration.token().is_cancelled());
    drop(registration);
    assert!(registry.current_token(scope, id).is_none());
}

#[tokio::test]
async fn should_allow_only_one_terminal_owner_when_cancel_races_completion() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_single_terminal_owner(db, "batch-cancel-complete-race").await;
}

#[tokio::test]
#[ignore = "requires MUMU_R3_POSTGRES_URL for a fresh isolated PostgreSQL database"]
async fn postgres_batch_generation_races_and_late_progress() {
    let url = std::env::var("MUMU_R3_POSTGRES_URL").expect("isolated PostgreSQL test database");
    let db = Database::connect(url).await.unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    assert_exclusive_claim(&db, "pg-claim").await;
    assert_resume_position_until_claim(&db).await;
    assert_generation_failure_ownership(&db).await;
    assert_analysis_rejects_generation_writes(&db).await;
    assert_edited_batch_chapter_is_preserved(&db).await;
    assert_late_steps_rejected(&db).await;
    assert_superseded_analysis_rejected(&db).await;
    assert_cancel_preserves_progress(&db).await;
    assert_model_wait_checks_snapshot(&db).await;
    assert_model_activity(&db).await;
    assert_retry_backoff_stops(&db).await;
    for i in 0..8 {
        assert_single_terminal_owner(db.clone(), &format!("pg-terminal-{i}")).await;
    }
    let id = "pg-retry";
    seed_cancel_runtime_owner_fixture(&db, id, "user-retry").await;
    let plan = retry_plan_for_running_task();
    let (a, b) = tokio::join!(
        plan.persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3"))),
        plan.persist(&db, id, RetryCause::Generation(Some("chapter-cancel-3")))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    let row = batch_generation_task::Entity::find_by_id(id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.current_retry_count, 1);
}

async fn assert_single_terminal_owner(db: DatabaseConnection, batch_id: &str) {
    let user_id = "user-cancel-complete-race";
    seed_cancel_runtime_owner_fixture(&db, batch_id, user_id).await;
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, batch_id);
    let token = registration.token();
    let chapter_model = chapter::Model {
        id: "chapter-cancel-4".to_string(),
        project_id: "project-cancel-db-smoke".to_string(),
        chapter_number: 4,
        title: "终章".to_string(),
        content: Some("已持久化终章正文".to_string()),
        summary: None,
        word_count: 1200,
        status: "completed".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let previous = chapter::Model {
        id: "chapter-cancel-3".into(),
        chapter_number: 3,
        ..chapter_model.clone()
    };
    super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&previous, 2, 3, 0)
        .persist(&db, batch_id)
        .await
        .unwrap();
    super::BatchGenerationRuntimePersistencePlan::chapter_started(&chapter_model, 2, 3, 0)
        .persist(&db, batch_id)
        .await
        .unwrap();
    let running = batch_generation_task::Entity::find_by_id(batch_id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(3));

    let cancel_db = db.clone();
    let cancel_barrier = barrier.clone();
    let cancel_task_id = batch_id.to_string();
    let cancel_user_id = user_id.to_string();
    let cancel_handle = tokio::spawn(async move {
        cancel_barrier.wait().await;
        super::cancel_owned_batch_generation_runtime_command(
            &cancel_db,
            &cancel_task_id,
            &cancel_user_id,
        )
        .await
    });

    let completion_db = db.clone();
    let completion_barrier = barrier.clone();
    let completion_task_id = batch_id.to_string();
    let completion_handle = tokio::spawn(async move {
        completion_barrier.wait().await;
        super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&chapter_model, 3, 3, 0)
            .persist(&completion_db, &completion_task_id)
            .await
    });

    barrier.wait().await;
    let (cancel_result, completion_result) = tokio::join!(cancel_handle, completion_handle);
    let cancel_result = cancel_result.expect("join cancel competitor");
    let completion_result = completion_result.expect("join completion competitor");
    assert_ne!(
        cancel_result.is_ok(),
        completion_result.is_ok(),
        "exactly one terminal CAS owner must succeed: cancel={cancel_result:?}, completion={completion_result:?}"
    );

    let terminal_task = batch_generation_task::Entity::find_by_id(batch_id)
        .one(&db)
        .await
        .expect("load terminal race task")
        .expect("terminal race task exists");
    assert!(super::runtime_snapshot_owner::persist_running_snapshot(
        &db,
        &attempt_for_task(&running),
        json!({"phase":"late_analysis"})
    )
    .await
    .is_err());
    let mut stale = terminal_task.clone();
    stale.status = "running".into();
    stale.started_at = Some(chrono::Utc::now().naive_utc() - chrono::Duration::hours(1));
    use crate::services::chapters::batch_generation::read_context::recover_generation_task_if_needed_with_snapshot;
    let (state, changed) = recover_generation_task_if_needed_with_snapshot(&db, stale, None)
        .await
        .unwrap();
    let (observed, observed_snapshot) = state.into_parts();
    assert!(!changed);
    assert_eq!(observed, terminal_task);
    let terminal_snapshot = batch_generation_snapshot::Entity::find()
        .filter(batch_generation_snapshot::Column::BatchTaskId.eq(batch_id))
        .one(&db)
        .await
        .expect("load terminal race snapshot")
        .expect("terminal race snapshot exists");
    assert_eq!(observed_snapshot.as_ref(), Some(&terminal_snapshot));
    let terminal_runtime_state = terminal_snapshot
        .workflow_runtime_state
        .expect("terminal race runtime state");

    match terminal_task.status.as_str() {
        "cancelled" => {
            assert!(cancel_result.is_ok());
            assert!(completion_result
                .expect_err("cancel winner must reject completion")
                .contains("rejected by terminal task status"));
            assert!(token.is_cancelled());
            assert_eq!(terminal_runtime_state["phase"], "cancelled");
        }
        "completed" => {
            assert!(completion_result.is_ok());
            assert!(cancel_result.is_err());
            assert!(!token.is_cancelled());
            assert_eq!(terminal_runtime_state["phase"], "completed");
        }
        other => panic!("unexpected terminal race status: {other}"),
    }
    registration.cleanup();
}

#[tokio::test]
async fn cancel_snapshot_failure_rolls_back_task_and_keeps_worker_running() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "cancel-snapshot-failure";
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-cancel").await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    let before = snapshot().await.unwrap().unwrap();
    db.execute_unprepared(
        "CREATE TRIGGER reject_cancel_snapshot BEFORE UPDATE ON batch_generation_snapshots
         WHEN json_extract(NEW.workflow_runtime_state, '$.last_event') = 'cancelled'
         BEGIN SELECT RAISE(ABORT, 'cancel snapshot rejected'); END",
    )
    .await
    .unwrap();
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, id);
    let error = super::cancel_owned_batch_generation_runtime_command(&db, id, &task.user_id)
        .await
        .unwrap_err();
    assert!(
        matches!(error, super::CancelBatchGenerationTaskCommandError::Domain(detail)
        if detail.contains("cancel snapshot rejected"))
    );
    assert!(!registration.token().is_cancelled());
    registration.cleanup();
    assert_eq!(
        batch_generation_task::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap(),
        Some(task)
    );
    assert_eq!(snapshot().await.unwrap(), Some(before));
}

#[tokio::test]
async fn should_not_signal_batch_token_when_cancel_persistence_fails() {
    let db = crate::services::chapters::test_support::task_db().await;
    let batch_id = "batch-cancel-db-persist-failure";
    let user_id = "user-cancel-db-persist-failure";
    seed_cancel_runtime_owner_fixture(&db, batch_id, user_id).await;
    db.execute_unprepared(
        "CREATE TRIGGER reject_batch_cancel_update BEFORE UPDATE ON batch_generation_tasks              BEGIN SELECT RAISE(FAIL, 'injected cancel persistence failure'); END;",
    )
    .await
    .expect("install cancel persistence failure trigger");
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, batch_id);
    let token = registration.token();

    let error = super::cancel_owned_batch_generation_runtime_command(&db, batch_id, user_id)
        .await
        .expect_err("injected persistence failure should reject cancel command");

    assert!(matches!(
        error,
        super::CancelBatchGenerationTaskCommandError::Domain(ref detail)
            if detail.contains("injected cancel persistence failure")
    ));
    assert!(!token.is_cancelled());
    let unchanged_task = batch_generation_task::Entity::find_by_id(batch_id)
        .one(&db)
        .await
        .expect("load task after failed cancellation")
        .expect("task exists after failed cancellation");
    assert_eq!(unchanged_task.status, "running");
    registration.cleanup();
}

#[test]
fn should_build_batch_generation_execution_input_from_runtime_owner() {
    let input = build_batch_generation_execution_input(
        "user-10".to_string(),
        vec!["chapter-3".to_string()],
        2800,
        SingleChapterGenerationCompatOptions::default(),
        PreparedGenerationExecutionConfig {
            ai_config: AIConfig::default(),
            provider_payload: crate::services::chapters::generation::prompt::build_placeholder_prompt_context_provider_payload(),
                        role_policy_context: None,
        },
        test_candidate_gateway_config(),
    );

    assert_eq!(input.user_id, "user-10");
    assert_eq!(input.chapter_ids, vec!["chapter-3".to_string()]);
    assert_eq!(input.target_word_count, 2800);
    assert_eq!(input.ai_config.provider, AIConfig::default().provider);
    assert!(input.candidate_gateway_config.rust_executor_enabled);
}

#[test]
fn should_build_batch_generation_launch_input_from_runtime_state_seed_owner() {
    let request_runtime_state = BatchGenerationRequestRuntimeState::new(
        SingleChapterGenerationCompatOptions {
            enable_analysis: true,
            enable_mcp: true,
            web_research_enabled: true,
            web_research_query: Some("江南夜航税卡".to_string()),
            quality_notes: Some("保留动作反馈".to_string()),
            ..SingleChapterGenerationCompatOptions::default()
        },
        Some("gpt-4.1".to_string()),
    );
    let quality_summary = json!({
        "overall_score": 82,
        "repair_guidance": {
            "summary": "历史摘要",
            "repair_targets": ["历史目标"],
            "preserve_strengths": ["历史优势"],
            "focus_areas": ["节奏"]
        }
    });
    let latest_quality_metrics = json!({
        "overall_score": 79,
        "repair_guidance": {
            "summary": "最新建议优先压缩说明",
            "repair_targets": ["最新目标", "历史目标"],
            "preserve_strengths": ["最新优势"],
            "focus_areas": ["节奏", "信息密度"]
        },
        "quality_gate": {
            "decision": "auto_repair",
            "label": "建议继续修复"
        }
    });
    let runtime_state_seed =
        build_batch_generation_runtime_state_payload_from_parts_with_explicit_payload(
            &request_runtime_state,
            None,
            Some(&quality_summary),
            Some(&latest_quality_metrics),
        );

    let input = build_batch_generation_runtime_launch_input_from_runtime_state_seed(
        "user-10".to_string(),
        vec!["chapter-3".to_string(), "chapter-4".to_string()],
        3200,
        &request_runtime_state,
        Some(&runtime_state_seed),
        PreparedGenerationExecutionConfig {
            ai_config: AIConfig::default(),
            provider_payload: crate::services::chapters::generation::prompt::build_placeholder_prompt_context_provider_payload(),
                        role_policy_context: None,
        },
        test_candidate_gateway_config(),
    );

    assert_eq!(input.user_id, "user-10");
    assert_eq!(
        input.chapter_ids,
        vec!["chapter-3".to_string(), "chapter-4".to_string()]
    );
    assert_eq!(input.target_word_count, 3200);
    assert_eq!(
        input.compat_options.story_repair_summary(),
        "最新建议优先压缩说明"
    );
    assert_eq!(
        input.compat_options.story_repair_targets(),
        &["最新目标".to_string(), "历史目标".to_string()]
    );
    assert_eq!(
        input.compat_options.story_preserve_strengths(),
        &["最新优势".to_string(), "历史优势".to_string()]
    );
    assert_eq!(input.compat_options.quality_notes(), "保留动作反馈");
    assert_eq!(
        input.compat_options.web_research_query(),
        Some("江南夜航税卡")
    );

    let (startup_snapshot_plan, startup_input) =
        super::build_batch_generation_startup_snapshot_and_runtime_launch_input_from_runtime_state_seed(
            "user-10".to_string(),
            vec!["chapter-3".to_string(), "chapter-4".to_string()],
            2,
            3200,
            runtime_state_seed,
            PreparedGenerationExecutionConfig {
                ai_config: AIConfig::default(),
                provider_payload: crate::services::chapters::generation::prompt::build_placeholder_prompt_context_provider_payload(),
                                role_policy_context: None,
            },
            test_candidate_gateway_config(),
        );

    assert_eq!(
        startup_snapshot_plan.runtime_state()["candidate_gateway"]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(
        startup_snapshot_plan.runtime_state()["candidate_gateway"]["rollback_boundary"],
        "test_batch_candidate_gateway"
    );
    assert!(startup_input.candidate_gateway_config.rust_executor_enabled);
}

#[test]
fn should_build_batch_generation_runtime_session_from_execution_owner() {
    let resolved_policy = resolve_role_model_policy(
        RoleModelResolutionInput {
            intent_kind: GenerationIntentKind::BatchChapterGenerate,
            policy: &RoleModelPolicyV1::default(),
            route_provider: None,
            route_model: None,
            global_provider: Some("openai"),
            global_model: Some("gpt-4.1"),
            runtime_default_provider: "openai",
        },
        |_| "gpt-4.1-mini".to_string(),
    )
    .expect("resolve batch role model policy");
    let (session, chapter_ids) =
        BatchGenerationRuntimeSession::from_execution_input(BatchGenerationExecutionInput {
            user_id: "user-10".to_string(),
            chapter_ids: vec!["chapter-3".to_string(), "chapter-4".to_string()],
            target_word_count: 2800,
            compat_options: SingleChapterGenerationCompatOptions::default(),
            ai_config: AIConfig::default(),
            role_policy_context: Some(PreparedRoleModelPolicyContext {
                resolved_policy,
                allow_model_fallback: false,
            }),
            candidate_gateway_config: test_candidate_gateway_config(),
        });

    assert_eq!(session.user_id, "user-10");
    assert_eq!(session.target_word_count, 2800);
    assert_eq!(session.total_chapters, 2);
    assert!(session.candidate_gateway_config.rust_executor_enabled);
    assert!(!session.candidate_gateway_config.fallback_on_rust_error);
    let role_policy_context = session
        .role_policy_context
        .as_ref()
        .expect("batch role policy context should reach runtime session");
    assert_eq!(
        role_policy_context.resolved_policy.role,
        GenerationRole::Writer
    );
    assert!(!role_policy_context.allow_model_fallback);
    assert_eq!(
        session.compat_options,
        SingleChapterGenerationCompatOptions::default()
    );
    assert_eq!(
        chapter_ids,
        vec!["chapter-3".to_string(), "chapter-4".to_string()]
    );
}

#[test]
fn should_build_selected_candidate_event_snapshot_from_generated_result_owner() {
    let snapshot = super::build_batch_generation_selected_candidate_event_snapshot(
        &GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 1200,
            selected_candidate_event_source: Some(json!({
                "full_content": "候选正文",
                "candidate_chunks": ["候选", "正文"],
                "candidate_index": 1,
                "candidate_count": 2,
                "winner_candidate_index": 1,
                "generation_path": "rust_candidate_executor",
                "quality_gate_plan": {"action": "continue"}
            })),
            ..Default::default()
        },
        true,
    )
    .expect("selected candidate event snapshot");

    assert_eq!(snapshot["last_event"], "selected_candidate");
    assert_eq!(snapshot["selected_candidate_events"][0]["type"], "progress");
    assert_eq!(
        snapshot["selected_candidate_events"][0]["generation_path"],
        "rust_candidate_executor"
    );
    assert_eq!(snapshot["selected_candidate_events"][1]["type"], "chunk");
    assert_eq!(snapshot["selected_candidate_events"][2]["content"], "正文");
}

#[test]
fn should_skip_selected_candidate_chunks_for_retry_gate_snapshot() {
    let snapshot = super::build_batch_generation_selected_candidate_event_snapshot(
        &GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 1200,
            selected_candidate_event_source: Some(json!({
                "full_content": "候选正文",
                "candidate_chunks": ["候选", "正文"],
                "quality_gate_plan": {"action": "retry"}
            })),
            ..Default::default()
        },
        true,
    )
    .expect("selected candidate event snapshot");

    let events = snapshot["selected_candidate_events"]
        .as_array()
        .expect("selected candidate events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["type"], "progress");
}

#[test]
fn should_reuse_single_generation_prompt_overrides_for_batch_runtime() {
    let compat = SingleChapterGenerationCompatOptions {
        style_id: None,
        enable_analysis: true,
        enable_mcp: true,
        web_research_enabled: true,
        web_research_query: Some("民国商会夜航协定".to_string()),
        narrative_perspective: Some("第一人称".to_string()),
        creative_mode: Some("hook".to_string()),
        story_focus: Some("advance_plot".to_string()),
        plot_stage: Some("climax".to_string()),
        story_creation_brief: Some("本章推进夜航谈判破局".to_string()),
        quality_preset: Some("immersive".to_string()),
        quality_notes: Some("压缩说明，强化动作反馈".to_string()),
        story_repair_summary: Some("中段节奏过慢".to_string()),
        story_repair_targets: vec!["提前冲突触发".to_string()],
        story_preserve_strengths: vec!["结尾钩子".to_string()],
    };

    let overrides = build_prompt_overrides_from_compat_options(&compat);

    assert_eq!(overrides.narrative_perspective.as_deref(), Some("第一人称"));
    assert_eq!(overrides.creative_mode.as_deref(), Some("hook"));
    assert_eq!(overrides.story_focus.as_deref(), Some("advance_plot"));
    assert_eq!(overrides.plot_stage.as_deref(), Some("climax"));
    assert_eq!(
        overrides.story_creation_brief.as_deref(),
        Some("本章推进夜航谈判破局")
    );
    assert_eq!(overrides.quality_preset.as_deref(), Some("immersive"));
    assert_eq!(
        overrides.quality_notes.as_deref(),
        Some("压缩说明，强化动作反馈")
    );
    assert!(overrides.web_research_enabled);
    assert_eq!(
        overrides.web_research_query.as_deref(),
        Some("民国商会夜航协定")
    );
    assert_eq!(
        overrides.story_repair_summary.as_deref(),
        Some("中段节奏过慢")
    );
    assert_eq!(
        overrides.story_repair_targets,
        vec!["提前冲突触发".to_string()]
    );
    assert_eq!(
        overrides.story_preserve_strengths,
        vec!["结尾钩子".to_string()]
    );
}

#[test]
fn should_build_completed_batch_generation_analysis_snapshot() {
    let snapshot = super::build_batch_generation_analysis_completed_snapshot(
        &GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 1234,
            ..Default::default()
        },
        1,
    );

    assert_eq!(snapshot["analysis_task_message"], "第 3 章分析完成");
    assert_eq!(snapshot["analysis_task_progress"], 100);
    assert!(snapshot["analysis_last_error"].is_null());
    assert_eq!(snapshot["analysis_retry_count"], 1);
    assert_eq!(snapshot["analysis_max_retries"], 3);
    assert_eq!(snapshot["last_event"], "analysis_completed");
    assert_eq!(snapshot["last_message"], "第 3 章分析完成");
    assert_eq!(snapshot["progress"], 100);
    assert!(snapshot.get("quality_gate_decision").is_none());
    assert!(snapshot.get("quality_gate_label").is_none());
    assert!(snapshot.get("phase").is_none());
}

#[tokio::test]
async fn should_build_batch_generation_analysis_started_persistence_plan() {
    let plan = super::BatchGenerationAnalysisStartedPersistencePlan::from_generated_result(
        Some("analysis-task-3"),
        &GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 1234,
            ..Default::default()
        },
        1,
    );

    assert_eq!(plan.started_snapshot["analysis_task_id"], "analysis-task-3");
    assert_eq!(plan.started_snapshot["last_event"], "analysis_started");
    assert_eq!(plan.started_snapshot["last_message"], "正在分析章节");
    assert_eq!(plan.started_snapshot["progress"], 85);
    assert_eq!(plan.started_snapshot["phase"], "parsing");
    assert_eq!(
        plan.started_snapshot["analysis_task_message"],
        "第 3 章分析任务已启动"
    );
    assert_eq!(plan.started_snapshot["analysis_task_progress"], 85);
    assert_eq!(
        plan.started_snapshot["analysis_started_chapter_id"],
        "chapter-3"
    );
    assert_eq!(plan.started_snapshot["analysis_started_chapter_number"], 3);
    assert_eq!(plan.started_snapshot["analysis_retry_count"], 1);
    assert_eq!(plan.started_snapshot["analysis_max_retries"], 3);
    assert!(plan.started_snapshot["analysis_started_at"]
        .as_str()
        .is_some_and(|started_at| !started_at.is_empty()));
}

#[tokio::test]
async fn should_build_batch_generation_analysis_started_persistence_plan_without_task_id() {
    let plan = super::BatchGenerationAnalysisStartedPersistencePlan::from_generated_result(
        None,
        &GeneratedChapterResult {
            chapter_id: "chapter-5".to_string(),
            chapter_number: 5,
            title: "第五章".to_string(),
            content: "正文".to_string(),
            word_count: 1536,
            ..Default::default()
        },
        0,
    );

    assert!(plan.started_snapshot["analysis_task_id"].is_null());
    assert_eq!(plan.started_snapshot["last_event"], "analysis_started");
    assert_eq!(plan.started_snapshot["last_message"], "正在分析章节");
    assert_eq!(plan.started_snapshot["progress"], 85);
    assert_eq!(plan.started_snapshot["phase"], "parsing");
    assert_eq!(
        plan.started_snapshot["analysis_task_message"],
        "第 5 章分析任务已启动"
    );
    assert_eq!(plan.started_snapshot["analysis_task_progress"], 85);
    assert_eq!(
        plan.started_snapshot["analysis_started_chapter_id"],
        "chapter-5"
    );
    assert_eq!(plan.started_snapshot["analysis_started_chapter_number"], 5);
    assert_eq!(plan.started_snapshot["analysis_retry_count"], 0);
    assert_eq!(plan.started_snapshot["analysis_max_retries"], 3);
    assert!(plan.started_snapshot["analysis_started_at"]
        .as_str()
        .is_some_and(|started_at| !started_at.is_empty()));
}

#[tokio::test]
async fn batch_analysis_failure_keeps_generation_and_analysis_counts_separate() {
    for (analysis_retry, error) in [(0, "章节不存在或内容为空"), (2, "timeout")] {
        let db = crate::services::chapters::test_support::task_db().await;
        let (task, plan, chapter, child) = seed_analysis_result(&db, analysis_retry).await;
        let mut active: batch_generation_task::ActiveModel = task.into();
        active.current_retry_count = Set(1);
        let task = active.update(&db).await.unwrap();
        let result = BatchGenerationAnalysisAttemptPlan::resolve_result(
            &db,
            &attempt_for_task(&task),
            &plan.generated_result,
            analysis_key(Some(&child.id), analysis_retry),
            Err(error.into()),
        )
        .await;
        let Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Analysis { message, key }) =
            result
        else {
            panic!("analysis must stop without another retry");
        };
        BatchGenerationPostAnalysisTerminalPlan::on_failure(
            &chapter,
            &BatchGenerationStepProgress::new(task.completed_chapters, task.total_chapters),
            message,
            key,
        )
        .execute(&db, &task.id, task.current_retry_count)
        .await;

        let failed = batch_generation_task::Entity::find_by_id(&task.id)
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        let state = super::load_chapter_generation_snapshot(&db, &task.id)
            .await
            .unwrap()
            .unwrap()
            .workflow_runtime_state
            .unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.current_retry_count, task.current_retry_count);
        assert_eq!(
            failed.failed_chapters[0]["retry_count"],
            task.current_retry_count
        );
        assert_eq!(state["analysis_retry_count"], analysis_retry);
        assert_eq!(state["analysis_max_retries"], 3);
        assert_eq!(state["analysis_last_error"], error);
        let reason = format!("分析失败，已重试{analysis_retry}次: {error}");
        assert_eq!(failed.failed_chapters[0]["error"], format!("章节{reason}"));
        assert_eq!(
            failed.error_message.unwrap(),
            format!("第{}章{reason}", chapter.chapter_number)
        );
    }
}

#[tokio::test]
async fn rejected_terminal_update_preserves_the_running_snapshot() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "terminal-failure";
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    seed_direct_analysis_checkpoint(&db, &task, 2).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    let before = snapshot().await.unwrap().unwrap();
    db.execute_unprepared(
        "CREATE TRIGGER reject_terminal BEFORE UPDATE ON batch_generation_tasks
         BEGIN SELECT RAISE(ABORT, 'terminal update rejected'); END",
    )
    .await
    .unwrap();
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = "chapter-cancel-3".into();
    let progress = BatchGenerationStepProgress::new(1, 3);
    let failure = BatchGenerationPostAnalysisTerminalPlan::on_failure(
        &chapter,
        &progress,
        "analysis failed".into(),
        analysis_key(None, 2),
    );
    let result = failure.clone().execute(&db, id, 0).await;
    assert_eq!(
        result,
        BatchGenerationAttemptProgression::Driver(
            super::BatchGenerationRuntimeDriverProgression::Stop
        )
    );
    assert_eq!(snapshot().await.unwrap().unwrap(), before);

    // 同一份失败计划在正常数据库中同时提交诊断和终态。
    let healthy = crate::services::chapters::test_support::task_db().await;
    let task = seed_cancel_runtime_owner_fixture(&healthy, id, "user-1").await;
    seed_direct_analysis_checkpoint(&healthy, &task, 2).await;
    failure.execute(&healthy, id, 0).await;
    let task = batch_generation_task::Entity::find_by_id(id)
        .one(&healthy)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, "failed");
    let state = super::load_chapter_generation_snapshot(&healthy, id)
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(state["last_event"], "error");
    assert_eq!(state["analysis_last_error"], "analysis failed");
    assert_eq!(state["analysis_retry_count"], 2);
    assert!(state["analysis_task_id"].is_null());
}

#[tokio::test]
async fn analysis_checkpoint_failure_cannot_publish_partial_quality_or_retry() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "analysis-write-failure";
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-1").await;
    seed_direct_analysis_checkpoint(&db, &task, 0).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    let before = snapshot().await.unwrap().unwrap();
    db.execute_unprepared(
        "CREATE TRIGGER reject_analysis BEFORE UPDATE ON batch_generation_snapshots
         WHEN json_extract(NEW.workflow_runtime_state, '$.last_event') IN ('analysis_completed','analysis_retry')
         BEGIN SELECT RAISE(ABORT, 'analysis checkpoint rejected'); END"
    ).await.unwrap();
    let completion = super::BatchGenerationAnalysisCompletionPersistencePlan {
        current_quality_snapshot: Some(json!({"latest_quality_metrics":{"overall_score":91}})),
        completed_snapshot: json!({"last_event":"analysis_completed"}),
    };
    let txn = attempt_for_task(&task).begin_progress(&db).await.unwrap();
    assert!(completion.persist(txn, &task.id).await.is_err());
    assert_eq!(snapshot().await.unwrap().unwrap(), before);
    let retry = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        3,
        "timeout".into(),
        0,
    );
    assert!(retry
        .persist_and_resolve(&db, &attempt_for_task(&task), analysis_key(None, 0))
        .await
        .is_err());
    assert_eq!(snapshot().await.unwrap().unwrap(), before);
}

async fn insert_batch_project(db: &DatabaseConnection, task: &batch_generation_task::Model) {
    use crate::models::project;
    project::ActiveModel {
        id: Set(task.project_id.clone()),
        user_id: Set(task.user_id.clone()),
        title: Set("测试".into()),
        target_words: Set(10000),
        current_words: Set(2),
        status: Set("active".into()),
        wizard_status: Set("completed".into()),
        wizard_step: Set(0),
        outline_mode: Set("one-to-one".into()),
        character_count: Set(0),
        created_at: Set(chrono::Utc::now().naive_utc()),
        ..Default::default()
    }
    .insert(db)
    .await
    .unwrap();
}

async fn seed_analysis_start(
    db: &DatabaseConnection,
) -> (
    batch_generation_task::Model,
    BatchGenerationAnalysisAttemptPlan,
) {
    use crate::models::{analysis_task, project};
    use sea_orm::IntoActiveModel;
    let backend = db.get_database_backend();
    let schema = Schema::new(backend);
    for table in [
        schema.create_table_from_entity(project::Entity),
        schema.create_table_from_entity(chapter::Entity),
        schema.create_table_from_entity(analysis_task::Entity),
    ] {
        db.execute(backend.build(&table)).await.unwrap();
    }
    let task = seed_cancel_runtime_owner_fixture(db, "analysis-start", "user-1").await;
    insert_batch_project(db, &task).await;
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = task.current_chapter_id.clone().unwrap();
    chapter.project_id = task.project_id.clone();
    let chapter = chapter.into_active_model().insert(db).await.unwrap();
    let generated = GeneratedChapterResult {
        chapter_id: chapter.id,
        chapter_number: chapter.chapter_number,
        ..Default::default()
    };
    (
        task,
        BatchGenerationAnalysisAttemptPlan::from_generated_result(&generated, 0),
    )
}

#[tokio::test]
async fn analysis_status_scopes_latest_task_before_recovery() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_analysis_status_scope(&db).await;
}

async fn assert_analysis_status_scope(db: &DatabaseConnection) {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::analyze::build_analysis_task_active_model;
    use crate::services::chapters::analysis::runtime::query_owner::{
        build_batch_analysis_status_request_from_route_payload, load_analysis_task_status_payload,
        load_batch_analysis_task_status_payload, BatchAnalysisStatusRouteRequest,
    };
    let (batch, _) = seed_analysis_start(db).await;
    let chapter = batch.current_chapter_id.unwrap();
    let now = chrono::Utc::now().naive_utc();
    let mut foreign = Vec::new();
    for (id, user, project) in [
        ("other-user", "other", batch.project_id.as_str()),
        ("other-project", batch.user_id.as_str(), "other"),
    ] {
        let mut row = build_analysis_task_active_model(
            &chapter,
            user,
            project,
            now - chrono::Duration::minutes(4),
        );
        row.id = Set(id.into());
        foreign.push(row.insert(db).await.unwrap());
    }
    let single = || load_analysis_task_status_payload(db, &batch.user_id, &chapter);
    let many = || {
        load_batch_analysis_task_status_payload(
            db,
            &batch.user_id,
            build_batch_analysis_status_request_from_route_payload(
                BatchAnalysisStatusRouteRequest {
                    chapter_ids: vec![chapter.clone()],
                },
            ),
        )
    };
    assert_eq!(single().await.unwrap()["has_task"], false);
    assert_eq!(many().await.unwrap()["items"][&chapter]["status"], "none");
    for row in foreign {
        assert_eq!(
            analysis_task::Entity::find_by_id(&row.id)
                .one(db)
                .await
                .unwrap(),
            Some(row)
        );
    }
    for id in ["z", "a", "undated"] {
        let mut row =
            build_analysis_task_active_model(&chapter, &batch.user_id, &batch.project_id, now);
        row.id = Set(id.into());
        if id == "undated" {
            row.created_at = Set(None);
        }
        row.insert(db).await.unwrap();
    }
    assert_eq!(single().await.unwrap()["task_id"], "a");
    assert_eq!(many().await.unwrap()["items"][&chapter]["task_id"], "a");

    // 其他项目残留的同章节 ID 记录不能补齐本项目缺失的分析结果。
    use crate::models::plot_analysis;
    use crate::services::chapters::analysis::runtime::persistence_owner::build_plot_analysis_active_model;
    let backend = db.get_database_backend();
    db.execute(
        backend.build(&Schema::new(backend).create_table_from_entity(plot_analysis::Entity)),
    )
    .await
    .unwrap();
    let chapter_row = chapter::Entity::find_by_id(&chapter)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let mut report = build_plot_analysis_active_model(&chapter_row, &json!({}), now);
    report.project_id = Set("other".into());
    report.insert(db).await.unwrap();
    let mut completed: analysis_task::ActiveModel = analysis_task::Entity::find_by_id("a")
        .one(db)
        .await
        .unwrap()
        .unwrap()
        .into();
    completed.status = Set("completed".into());
    completed.update(db).await.unwrap();
    assert_eq!(single().await.unwrap()["error_code"], "analysis_missing");
    build_plot_analysis_active_model(&chapter_row, &json!({}), now)
        .insert(db)
        .await
        .unwrap();
    assert_eq!(single().await.unwrap()["status"], "completed");
}

#[tokio::test]
async fn batch_child_claim_rejects_stale_and_duplicate_dispatch() {
    use crate::models::analysis_task;
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan) = seed_analysis_start(&db).await;
    let attempt = attempt_for_task(&task);
    let AnalysisStart::Run(Some(prepared)) = plan.persist_started(&db, &attempt).await.unwrap()
    else {
        panic!("expected prepared analysis");
    };
    let read = || analysis_task::Entity::find_by_id(prepared.task_id()).one(&db);
    let pending = read().await.unwrap().unwrap();
    let old = analysis_key(Some(&pending.id), 1);
    let stale = attempt.for_analysis(&old);
    let rejected = prepared
        .clone()
        .execute(&db, &task.user_id, Some(&stale))
        .await;
    assert_eq!(read().await.unwrap(), Some(pending.clone()));
    assert_eq!(rejected, Err(super::chapter_commit::STALE.into()));

    let mut active: analysis_task::ActiveModel = pending.into();
    active.status = Set("running".into());
    active.started_at = Set(Some(chrono::Utc::now().naive_utc()));
    let running = active.update(&db).await.unwrap();
    let key = analysis_key(Some(&running.id), 0);
    let current = attempt.for_analysis(&key);
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let duplicate = prepared
        .clone()
        .execute(&db, &task.user_id, Some(&current))
        .await;
    assert_eq!(duplicate, Err(super::chapter_commit::STALE.into()));
    let result = BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt,
        &plan.generated_result,
        key,
        duplicate,
    )
    .await;
    assert!(matches!(
        result,
        Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Checkpoint)
    ));
    assert_eq!(snapshot().await.unwrap(), before);
    seed_direct_analysis_checkpoint(&db, &task, 1).await;
    let late = attempt
        .for_analysis(&analysis_key(Some(&running.id), 0))
        .begin_child_transition(&db, (&running).into(), "running")
        .await;
    assert_eq!(late.unwrap_err(), super::chapter_commit::STALE);
    assert_eq!(read().await.unwrap(), Some(running));
}

#[tokio::test]
async fn batch_child_claim_cannot_revive_expired_pending_analysis() {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::analyze::AnalysisTaskStage;
    use crate::services::chapters::batch_generation::read_context::task_recovery_owner::expire_pending_analysis_page;

    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan) = seed_analysis_start(&db).await;
    let attempt = attempt_for_task(&task);
    let AnalysisStart::Run(Some(prepared)) = plan.persist_started(&db, &attempt).await.unwrap()
    else {
        panic!("expected prepared analysis");
    };
    let id = prepared.task_id().to_owned();
    let read = || analysis_task::Entity::find_by_id(&id).one(&db);
    let mut child: analysis_task::ActiveModel = read().await.unwrap().unwrap().into();
    child.created_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(4),
    ));
    child.update(&db).await.unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    assert_eq!(
        expire_pending_analysis_page(&db, None)
            .await
            .unwrap()
            .expired,
        1
    );
    let failed = read().await.unwrap().unwrap();
    assert_eq!(failed.status, "failed");
    let key = analysis_key(Some(&id), 0);
    let current = attempt.for_analysis(&key);
    let result = prepared.execute(&db, &task.user_id, Some(&current)).await;
    assert_eq!(result, Err(AnalysisTaskStage::STATE_CHANGED_ERROR.into()));
    assert_eq!(read().await.unwrap(), Some(failed));
    assert_eq!(snapshot().await.unwrap(), before);
}

#[tokio::test]
async fn batch_child_claim_records_failure_only_after_a_successful_claim() {
    use crate::models::analysis_task;
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan) = seed_analysis_start(&db).await;
    let attempt = attempt_for_task(&task);
    let AnalysisStart::Run(Some(prepared)) = plan.persist_started(&db, &attempt).await.unwrap()
    else {
        panic!("expected prepared analysis");
    };
    let key = analysis_key(Some(prepared.task_id()), 0);
    let current = attempt.for_analysis(&key);
    let mut chapter: chapter::ActiveModel = chapter::Entity::find_by_id(attempt.chapter_id)
        .one(&db)
        .await
        .unwrap()
        .unwrap()
        .into();
    chapter.content = Set(None);
    chapter.update(&db).await.unwrap();
    let error = prepared
        .execute(&db, &task.user_id, Some(&current))
        .await
        .unwrap_err();
    assert_eq!(error, "章节不存在或内容为空");
    let child = analysis_task::Entity::find_by_id(key.task_id.unwrap())
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(child.status, "failed");
    assert!(child.started_at.is_some() && child.completed_at.is_some());
    assert_eq!(child.error_message, Some(error));
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_batch_child_claim_waits_for_retry_checkpoint() {
    use crate::models::analysis_task;
    use tokio::time::{timeout, Duration};
    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    let (task, plan) = seed_analysis_start(&db).await;
    let attempt = attempt_for_task(&task);
    let AnalysisStart::Run(Some(prepared)) = plan.persist_started(&db, &attempt).await.unwrap()
    else {
        panic!("expected prepared analysis");
    };
    let id = prepared.task_id().to_owned();
    let key = analysis_key(Some(&id), 0);
    let old = attempt.for_analysis(&key);
    let txn = attempt.begin_progress(&db).await.unwrap();
    super::upsert_batch_generation_runtime_snapshot(
        &txn,
        &task.id,
        json!({"last_event":"analysis_retry", "analysis_retry_count":1}),
    )
    .await
    .unwrap();
    let claim = prepared.execute(&db, &task.user_id, Some(&old));
    tokio::pin!(claim);
    assert!(timeout(Duration::from_millis(250), &mut claim)
        .await
        .is_err());
    txn.commit().await.unwrap();
    assert_eq!(
        timeout(Duration::from_secs(5), claim).await.unwrap(),
        Err(super::chapter_commit::STALE.into())
    );
    let child = analysis_task::Entity::find_by_id(id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(child.status, "pending");
    assert!(child.started_at.is_none());
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_analysis_timeout_respects_batch_heartbeat() {
    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    assert_analysis_heartbeat(&db).await;
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_analysis_status_scopes_latest_task_before_recovery() {
    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    assert_analysis_status_scope(&db).await;
}

#[tokio::test]
async fn running_analysis_scan_only_credits_the_linked_child_in_same_chapter() {
    use crate::models::analysis_task;
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, _, child) = seed_analysis_result(&db, 1).await;
    let (_, snapshot) = expire_batch_activity(&db, task).await;
    let mut row: analysis_task::ActiveModel = child.into();
    row.started_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(11),
    ));
    let mut other = row.update(&db).await.unwrap();
    other.id = "unrelated".into();
    analysis_task::ActiveModel::from(other)
        .insert(&db)
        .await
        .unwrap();
    let mut active: batch_generation_snapshot::ActiveModel = snapshot.into();
    active.updated_at = Set(Some(chrono::Utc::now().naive_utc()));
    active.update(&db).await.unwrap();

    let page = observe_running_analysis_page(&db, None).await.unwrap();
    assert_eq!((page.inactive, page.unreadable), (1, 0));
    assert_eq!(page.sample_inactive_task_id.as_deref(), Some("unrelated"));
}

#[tokio::test]
async fn running_analysis_scan_isolates_unreadable_batch_by_scope() {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;

    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, _, child) = seed_analysis_result(&db, 0).await;
    expire_batch_activity(&db, task).await;
    let mut row: analysis_task::ActiveModel = child.into();
    row.started_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(11),
    ));
    let child = row.update(&db).await.unwrap();
    for key in ["chapter", "project", "user"] {
        let mut other = child.clone();
        other.id = key.into();
        match key {
            "chapter" => other.chapter_id.push_str("-other"),
            "project" => other.project_id.push_str("-other"),
            _ => other.user_id.push_str("-other"),
        }
        analysis_task::ActiveModel::from(other)
            .insert(&db)
            .await
            .unwrap();
    }
    db.execute_unprepared(
        "UPDATE batch_generation_snapshots SET workflow_runtime_state = '{broken'",
    )
    .await
    .unwrap();
    let page = observe_running_analysis_page(&db, None).await.unwrap();
    assert_eq!((page.inactive, page.unreadable), (3, 1));
    assert_eq!(page.sample_inactive_task_id.as_deref(), Some("chapter"));
    assert!(
        analysis_task_status_payload(&db, &child.chapter_id, Some(child.clone()))
            .await
            .is_err()
    );
    assert_eq!(
        analysis_task::Entity::find_by_id(&child.id)
            .one(&db)
            .await
            .unwrap(),
        Some(child)
    );
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_running_analysis_scan_keeps_child_and_batch_on_one_snapshot() {
    use crate::models::analysis_task;
    use sea_orm::{DatabaseBackend, Statement};
    use tokio::time::{timeout, Duration};

    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    let (task, _, _, child) = seed_analysis_result(&db, 0).await;
    let (task, snapshot) = expire_batch_activity(&db, task).await;
    let mut row: analysis_task::ActiveModel = child.into();
    row.started_at = Set(Some(
        chrono::Utc::now().naive_utc() - chrono::Duration::minutes(11),
    ));
    let child = row.update(&db).await.unwrap();
    let mut active: batch_generation_snapshot::ActiveModel = snapshot.into();
    active.updated_at = Set(Some(chrono::Utc::now().naive_utc()));
    active.update(&db).await.unwrap();
    // 提交前有心跳，提交后子任务和父批次均已结束。混读才会看到无心跳的运行任务。
    let tx = db.begin().await.unwrap();
    tx.execute_unprepared("LOCK TABLE batch_generation_snapshots IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let finish = async {
        loop {
            let waiting = tx
                .query_one(Statement::from_string(
                    DatabaseBackend::Postgres,
                    "SELECT count(*) AS readers FROM pg_locks
                 WHERE NOT granted AND mode = 'AccessShareLock'
                 AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
                 AND relation = 'batch_generation_snapshots'::regclass",
                ))
                .await
                .unwrap()
                .unwrap();
            if waiting.try_get::<i64>("", "readers").unwrap() > 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut parent: batch_generation_task::ActiveModel = task.into();
        parent.status = Set("completed".into());
        parent.update(&tx).await.unwrap();
        let mut terminal: analysis_task::ActiveModel = child.into();
        terminal.status = Set("completed".into());
        terminal.update(&tx).await.unwrap();
        tx.commit().await.unwrap();
    };
    let ((), page) = timeout(Duration::from_secs(10), async {
        tokio::join!(finish, observe_running_analysis_page(&db, None))
    })
    .await
    .unwrap();
    let page = page.unwrap();
    assert_eq!((page.inactive, page.unreadable, page.undated), (0, 0, 0));
    assert_eq!(
        observe_running_analysis_page(&db, None)
            .await
            .unwrap()
            .inactive,
        0
    );
}

#[tokio::test]
async fn analysis_timeout_compares_legacy_batch_start_at_full_precision() {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;

    let db = crate::services::chapters::test_support::task_db().await;
    let (_, _, _, child) = seed_analysis_result(&db, 0).await;
    let mut row: analysis_task::ActiveModel = child.into();
    let base = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    for (millis, parent, expected) in [
        (0, "00:00:00.000000", "running"),
        (123, "00:00:00.123000", "running"),
        (123, "00:00:00.123001", "failed"),
    ] {
        row.started_at = Set(Some(base.and_hms_milli_opt(0, 0, 0, millis).unwrap()));
        let child = row.update(&db).await.unwrap();
        db.execute_unprepared(&format!(
            "UPDATE batch_generation_tasks SET started_at = '2020-01-01 {parent}'"
        ))
        .await
        .unwrap();
        let scan = observe_running_analysis_page(&db, None).await.unwrap();
        assert_eq!(scan.inactive, usize::from(expected == "failed"), "{parent}");
        let status = analysis_task_status_payload(&db, &child.chapter_id, Some(child.clone()))
            .await
            .unwrap();
        assert_eq!(status["status"], expected, "{parent}");
        assert_eq!(status["auto_recovered"], expected == "failed");
        row = child.into();
    }
}

#[tokio::test]
async fn analysis_timeout_rejects_unrelated_or_invalid_activity() {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;
    for case in [
        "old",
        "future",
        "retry",
        "missing",
        "published",
        "other-child",
        "other-run",
        "cancelled",
    ] {
        let db = crate::services::chapters::test_support::task_db().await;
        let (task, _, _, child) = seed_analysis_result(&db, 0).await;
        let now = chrono::Utc::now().naive_utc();
        let (task, snapshot) = expire_batch_activity(&db, task).await;
        let mut row: analysis_task::ActiveModel = child.into();
        row.started_at = Set(Some(now - chrono::Duration::minutes(12)));
        let child = row.update(&db).await.unwrap();
        let mut parent: batch_generation_task::ActiveModel = task.into();
        let mut state = snapshot.workflow_runtime_state.clone().unwrap();
        let mut activity = now;
        match case {
            "old" => activity = now - chrono::Duration::minutes(11),
            "future" => activity = now + chrono::Duration::hours(1),
            "retry" => state["analysis_retry_count"] = json!(-1),
            "missing" => {
                state.as_object_mut().unwrap().remove("analysis_task_id");
            }
            "published" => state[super::chapter_commit::KEY]["analysis"] = json!({"id":"saved"}),
            "other-child" => state["analysis_task_id"] = json!("other"),
            "other-run" => parent.started_at = Set(Some(now)),
            "cancelled" => parent.status = Set("cancelled".into()),
            _ => unreachable!(),
        }
        parent.update(&db).await.unwrap();
        let mut saved: batch_generation_snapshot::ActiveModel = snapshot.into();
        saved.workflow_runtime_state = Set(Some(state));
        saved.updated_at = Set(Some(activity));
        saved.update(&db).await.unwrap();
        let scan = observe_running_analysis_page(&db, None).await.unwrap();
        assert_eq!(
            scan.sample_inactive_task_id.as_ref(),
            Some(&child.id),
            "{case}"
        );
        let result = analysis_task_status_payload(&db, &child.chapter_id, Some(child.clone()))
            .await
            .unwrap();
        assert_eq!(result["auto_recovered"], true, "{case}");
    }
}

#[tokio::test]
async fn analysis_timeout_respects_only_its_current_batch_heartbeat() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_analysis_heartbeat(&db).await;
}

async fn assert_analysis_heartbeat(db: &DatabaseConnection) {
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;
    let (task, _, _, child) = seed_analysis_result(db, 1).await;
    let now = chrono::Utc::now().naive_utc();
    let (task, _) = expire_batch_activity(db, task).await;
    let mut row: analysis_task::ActiveModel = child.into();
    row.started_at = Set(Some(now - chrono::Duration::minutes(11)));
    let child = row.update(db).await.unwrap();
    let key = analysis_key(Some(&child.id), 1);
    let attempt = attempt_for_task(&task).for_analysis(&key);
    let status = || analysis_task_status_payload(db, &child.chapter_id, Some(child.clone()));
    if db.get_database_backend() == sea_orm::DatabaseBackend::Postgres {
        use tokio::time::{timeout, Duration};
        // 心跳已锁定子任务，超时读者必须等它提交后再判断，不能只看锁前样本。
        let txn = db.begin().await.unwrap();
        let snapshot = attempt.lock_model_snapshot(&txn).await.unwrap().unwrap();
        let mut heartbeat: batch_generation_snapshot::ActiveModel = snapshot.into();
        heartbeat.updated_at = Set(Some(chrono::Utc::now().naive_utc()));
        heartbeat.update(&txn).await.unwrap();
        let scan = timeout(
            Duration::from_secs(3),
            observe_running_analysis_page(db, None),
        )
        .await
        .expect("diagnostic waited for the batch lock")
        .unwrap();
        assert_eq!(scan.inactive, 1);
        let read = status();
        tokio::pin!(read);
        assert!(timeout(Duration::from_millis(250), &mut read)
            .await
            .is_err());
        txn.commit().await.unwrap();
        assert_eq!(
            timeout(Duration::from_secs(5), read)
                .await
                .unwrap()
                .unwrap()["status"],
            "running"
        );
    }
    let result = GenerationAttempt::Batch(&attempt)
        .wait_while_current(
            db,
            async {
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                Ok(status().await.unwrap())
            },
            Some(std::time::Duration::ZERO),
        )
        .await
        .unwrap();
    assert_eq!(result["status"], "running");
    assert_eq!(result["auto_recovered"], false);
    let before = super::load_chapter_generation_snapshot(db, &task.id)
        .await
        .unwrap();
    assert_eq!(
        observe_running_analysis_page(db, None)
            .await
            .unwrap()
            .inactive,
        0
    );
    assert_eq!(
        super::load_chapter_generation_snapshot(db, &task.id)
            .await
            .unwrap(),
        before
    );
    assert_eq!(
        analysis_task::Entity::find_by_id(&child.id)
            .one(db)
            .await
            .unwrap(),
        Some(child.clone())
    );
    seed_direct_analysis_checkpoint(db, &task, 2).await;
    assert_eq!(
        observe_running_analysis_page(db, None)
            .await
            .unwrap()
            .inactive,
        1
    );
    let result = status().await.unwrap();
    assert_eq!(result["status"], "failed");
    assert_eq!(result["auto_recovered"], true);
    assert_eq!(status().await.unwrap()["auto_recovered"], false);
}

#[tokio::test]
async fn analysis_start_survives_process_exit_as_a_pair() {
    use crate::models::analysis_task;
    use sea_orm::TransactionTrait;
    use std::{env, process};

    // 子进程直接退出，不运行 Rust 析构或进程内补偿。只使用本测试的临时文件。
    const CHILD: &str = "MUMU_ANALYSIS_EXIT_FIXTURE";
    if let Ok(phase) = env::var(CHILD) {
        let db = Database::connect("sqlite://analysis.db?mode=rwc")
            .await
            .unwrap();
        crate::services::chapters::test_support::create_task_tables(&db).await;
        if matches!(
            phase.as_str(),
            "before-result" | "after-result" | "after-publish"
        ) {
            exit_during_analysis_result(&db, &phase).await;
        }
        let (task, plan) = seed_analysis_start(&db).await;
        let attempt = attempt_for_task(&task);
        if phase == "before" {
            // 外层事务让两次写入在退出时仍未提交。
            let outer = db.begin().await.unwrap();
            let AnalysisStart::Run(Some(prepared)) =
                plan.persist_started(&outer, &attempt).await.unwrap()
            else {
                panic!("expected prepared analysis")
            };
            assert!(analysis_task::Entity::find_by_id(prepared.task_id())
                .one(&outer)
                .await
                .unwrap()
                .is_some());
            process::exit(73);
        }
        assert_eq!(phase, "after");
        assert!(matches!(
            plan.persist_started(&db, &attempt).await.unwrap(),
            AnalysisStart::Run(Some(_))
        ));
        process::exit(73);
    }

    for phase in [
        "before",
        "after",
        "before-result",
        "after-result",
        "after-publish",
    ] {
        let dir = env::temp_dir().join(format!("mumu-analysis-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let output = process::Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                std::thread::current().name().unwrap(),
                "--nocapture",
            ])
            .current_dir(&dir)
            .env(CHILD, phase)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(73), "{output:?}");
        let file = dir.join("analysis.db");
        let db = Database::connect(format!("sqlite://{}?mode=rw", file.display()))
            .await
            .unwrap();
        let state = super::load_chapter_generation_snapshot(&db, "analysis-start")
            .await
            .unwrap()
            .unwrap()
            .workflow_runtime_state
            .unwrap();
        if phase == "before" {
            assert!(analysis_task::Entity::find()
                .all(&db)
                .await
                .unwrap()
                .is_empty());
            assert_eq!(state["last_event"], "selected_candidate");
            assert!(state["analysis_task_id"].is_null());
        } else if phase == "after" {
            let rows = analysis_task::Entity::find().all(&db).await.unwrap();
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].status, "pending");
            assert_eq!(state["last_event"], "analysis_started");
            assert_eq!(state["analysis_task_id"], rows[0].id);
            assert_eq!(state["analysis_started_chapter_id"], rows[0].chapter_id);
        } else {
            assert_analysis_after_exit(&db, phase, &state).await;
        }
        db.close().await.unwrap();
        std::fs::remove_file(file).unwrap();
        let journal = dir.join("analysis.db-journal");
        if journal.exists() {
            std::fs::remove_file(journal).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}

#[tokio::test]
async fn expired_batch_recovers_only_its_unclaimed_analysis() {
    for case in [
        "pending",
        "running",
        "fresh",
        "other-user",
        "other-project",
        "other-chapter",
        "rollback",
    ] {
        let db = crate::services::chapters::test_support::task_db().await;
        assert_analysis_recovery(&db, case).await;
    }
}

async fn seed_analysis_resume(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
) -> batch_generation_task::Model {
    use crate::models::settings;
    // 仅余当前章节，恢复完成后无需请求下一章的模型。
    let mut active: batch_generation_task::ActiveModel = task.into();
    active.chapter_ids = Set(json!(["chapter-cancel-2", "chapter-cancel-3"]));
    active.chapter_count = Set(2);
    active.total_chapters = Set(2);
    let task_row = active.update(db).await.unwrap();
    let request = BatchGenerationRequestRuntimeState::new(
        SingleChapterGenerationCompatOptions {
            enable_analysis: true,
            ..Default::default()
        },
        None,
    );
    super::upsert_batch_generation_runtime_snapshot(
        db,
        &task_row.id,
        json!({"batch_request_runtime_state":request}),
    )
    .await
    .unwrap();
    let backend = db.get_database_backend();
    db.execute(backend.build(&Schema::new(backend).create_table_from_entity(settings::Entity)))
        .await
        .unwrap();
    crate::services::chapters::test_support::seed_resume_settings(db, &task_row.user_id).await;
    settings::Entity::update_many()
        .col_expr(
            settings::Column::ApiBaseUrl,
            sea_orm::sea_query::Expr::value("http://127.0.0.1:1/v1"),
        )
        .filter(settings::Column::UserId.eq(&task_row.user_id))
        .exec(db)
        .await
        .unwrap();
    task_row
}

async fn exit_during_analysis_result(db: &DatabaseConnection, phase: &str) -> ! {
    use crate::services::chapters::analysis::runtime::persistence_owner::{
        persist_chapter_analysis_result, write_chapter_analysis_result,
    };
    use crate::services::chapters::content_digest::chapter_content_digest;
    use sea_orm::TransactionTrait;
    let (task, plan, chapter, child) = seed_analysis_result(db, 2).await;
    let task = seed_analysis_resume(db, task).await;
    let key = analysis_key(Some(&child.id), plan.analysis_retry_count);
    let attempt = attempt_for_task(&task).for_analysis(&key);
    let payload = json!({"scores":{"overall":9.5,"pacing":9.5,"engagement":9.5}});
    let digest = chapter_content_digest(chapter.content.as_deref().unwrap());
    if phase == "before-result" {
        let txn = db.begin().await.unwrap();
        write_chapter_analysis_result(
            &txn,
            &task.user_id,
            &chapter,
            Some((&child).try_into().unwrap()),
            &digest,
            &payload,
            GenerationAttempt::Batch(&attempt),
        )
        .await
        .unwrap();
        std::process::exit(73);
    }
    let result = persist_chapter_analysis_result(
        db,
        &task.user_id,
        &chapter,
        Some((&child).try_into().unwrap()),
        &digest,
        &payload,
        GenerationAttempt::Batch(&attempt),
    )
    .await
    .unwrap();
    if phase == "after-publish" {
        BatchGenerationAnalysisAttemptPlan::resolve_result(
            db,
            &attempt,
            &plan.generated_result,
            analysis_key(Some(&child.id), plan.analysis_retry_count),
            Ok(result),
        )
        .await
        .unwrap();
    }
    std::process::exit(73);
}

async fn assert_analysis_after_exit(db: &DatabaseConnection, phase: &str, state: &Value) {
    use super::chapter_commit::KEY;
    use crate::models::{analysis_task, plot_analysis};
    use crate::services::chapters::batch_generation::{
        read_context::recover_generation_task_if_needed,
        resume_task_command::{
            resume_launch_owner::ResumeExecutionDispatchPlan,
            resume_task_command_owner::prepare_owned_batch_generation_resume,
        },
    };
    let id = "analysis-start";
    let task = || batch_generation_task::Entity::find_by_id(id).one(db);
    let rows = || plot_analysis::Entity::find().all(db);
    let children = || analysis_task::Entity::find().all(db);
    let child = children().await.unwrap();
    assert_eq!(child.len(), 1);
    let commit = &state[KEY];
    assert_eq!(commit["chapter_id"], "chapter-cancel-3");
    let results = rows().await.unwrap();
    if phase == "before-result" {
        assert!(results.is_empty());
        assert_eq!(child[0].status, "running");
        assert!(commit.get("analysis").is_none());
        assert_eq!(state["last_event"], "analysis_started");
        return;
    }
    assert_eq!(results.len(), 1);
    assert_eq!(child[0].status, "completed");
    assert_eq!(commit["analysis"]["id"], results[0].id);
    assert_eq!(commit["analysis"]["published"], phase == "after-publish");

    // 重启后只模拟时间流逝，原请求、章节范围和分析关联均来自退出前的数据库。
    let task_row = task().await.unwrap().unwrap();
    let (expired, _) = expire_batch_activity(db, task_row).await;
    let (state, changed) = recover_generation_task_if_needed(db, expired)
        .await
        .unwrap();
    let (failed, _) = state.into_parts();
    assert!(changed);
    assert_eq!(failed.status, "failed");
    if phase == "after-publish" {
        crate::api::chapters::batch_generation::resume_batch_via_http(db, id, &failed.user_id)
            .await;
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let saved = task().await.unwrap().unwrap();
                if !matches!(saved.status.as_str(), "pending" | "running")
                    && global_cooperative_cancellation_registry()
                        .current_token(CooperativeCancellationScope::BatchGeneration, id)
                        .is_none()
                {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("resumed executor should finish and release its token");
    } else {
        let launch = prepare_owned_batch_generation_resume(
            db,
            id,
            &failed.user_id,
            test_candidate_gateway_config(),
        )
        .await
        .unwrap();
        let ResumeExecutionDispatchPlan::Batch { runtime_input } = launch.dispatch_plan() else {
            panic!("expected batch resume");
        };
        assert_eq!(runtime_input.chapter_ids, ["chapter-cancel-3"]);
        assert!(runtime_input.compat_options.enable_analysis());
        let queued = launch
            .reset_persistence_plan()
            .clone()
            .persist(db)
            .await
            .unwrap();
        assert_eq!(task().await.unwrap().unwrap().status, "pending");
        BatchGenerationRuntimeLifecyclePlan::start(db, &queued, *runtime_input.clone()).await;
    }
    let done = task().await.unwrap().unwrap();
    assert_eq!(done.status, "completed", "{done:?}");
    assert_eq!(done.completed_chapters, 1);
    assert_eq!(done.total_chapters, 1);
    assert_eq!(children().await.unwrap(), child);
    assert_eq!(rows().await.unwrap(), results);
    let saved = super::load_chapter_generation_snapshot(db, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.latest_quality_metrics.unwrap()["overall_score"], 9.5);
    let restored = saved.workflow_runtime_state.unwrap();
    assert_eq!(restored[KEY], Value::Null);
    assert_eq!(
        restored["batch_last_completed_chapter_id"],
        "chapter-cancel-3"
    );
    let history = saved.quality_metrics_history.unwrap();
    assert_eq!(
        history
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["overall_score"] == 9.5)
            .count(),
        1,
        "{history}"
    );
}

async fn expire_batch_activity(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
) -> (
    batch_generation_task::Model,
    batch_generation_snapshot::Model,
) {
    use sea_orm::IntoActiveModel;
    let old = chrono::Utc::now().naive_utc() - chrono::Duration::minutes(20);
    let mut snapshot = super::load_chapter_generation_snapshot(db, &task.id)
        .await
        .unwrap()
        .unwrap();
    snapshot
        .workflow_runtime_state
        .as_mut()
        .unwrap()
        .as_object_mut()
        .unwrap()
        .remove("updated_at");
    snapshot.updated_at = Some(old);
    let mut active = snapshot.clone().into_active_model();
    active.updated_at = Set(snapshot.updated_at);
    active.workflow_runtime_state = Set(snapshot.workflow_runtime_state);
    let snapshot = active.update(db).await.unwrap();
    let mut batch = task.into_active_model();
    batch.started_at = Set(Some(old));
    let batch = batch.update(db).await.unwrap();
    (batch, snapshot)
}

async fn assert_analysis_recovery(db: &DatabaseConnection, case: &str) {
    use crate::models::analysis_task;
    use crate::services::chapters::batch_generation::read_context::recover_generation_task_if_needed;
    use sea_orm::IntoActiveModel;
    let (task, plan) = seed_analysis_start(db).await;
    let AnalysisStart::Run(Some(prepared)) = plan
        .persist_started(db, &attempt_for_task(&task))
        .await
        .unwrap()
    else {
        panic!("expected prepared analysis")
    };
    let child = || analysis_task::Entity::find_by_id(prepared.task_id()).one(db);
    let old = chrono::Utc::now().naive_utc() - chrono::Duration::minutes(20);
    let mut analysis = child().await.unwrap().unwrap().into_active_model();
    analysis.created_at = Set(Some(old));
    match case {
        "running" => {
            analysis.status = Set("running".into());
            analysis.started_at = Set(Some(old));
        }
        "fresh" => analysis.created_at = Set(Some(chrono::Utc::now().naive_utc())),
        "other-user" => analysis.user_id = Set("another-user".into()),
        "other-project" => analysis.project_id = Set("another-project".into()),
        "other-chapter" => analysis.chapter_id = Set("another-chapter".into()),
        "pending" | "rollback" => {}
        _ => panic!("unknown test case"),
    }
    let before = analysis.update(db).await.unwrap();
    let (batch, snapshot) = expire_batch_activity(db, task).await;
    if case == "rollback" {
        db.execute_unprepared(
            "CREATE TRIGGER reject_batch_timeout BEFORE UPDATE ON batch_generation_tasks
            BEGIN SELECT RAISE(ABORT, 'timeout rejected'); END",
        )
        .await
        .unwrap();
    }
    let result = recover_generation_task_if_needed(db, batch.clone()).await;
    let after = child().await.unwrap().unwrap();
    if case == "rollback" {
        assert!(result.is_err());
        assert_eq!(
            batch_generation_task::Entity::find_by_id(&batch.id)
                .one(db)
                .await
                .unwrap(),
            Some(batch.clone())
        );
    } else {
        let (updated, changed) = result.unwrap();
        assert!(changed);
        assert_eq!(updated.task().status, "failed");
        assert_eq!(updated.snapshot(), Some(&snapshot));
    }
    assert_eq!(
        super::load_chapter_generation_snapshot(db, &batch.id)
            .await
            .unwrap(),
        Some(snapshot)
    );
    if case == "pending" {
        assert_eq!(after.status, "failed");
        assert!(after.completed_at.is_some());
        assert!(after.error_message.unwrap().contains("3分钟"));
    } else {
        assert_eq!(before, after, "{case}");
    }
}

#[tokio::test]
#[ignore = "requires MUMU_R3_POSTGRES_URL for a fresh isolated PostgreSQL database"]
async fn postgres_batch_analysis_start_and_recovery() {
    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    assert_analysis_recovery(&db, "pending").await;
    // 在独立测试库制造插入冲突，验证 PostgreSQL 事务报错后的直接分析回退。
    db.execute_unprepared("CREATE UNIQUE INDEX reject_second_task ON analysis_tasks (chapter_id)")
        .await
        .unwrap();
    let task = seed_cancel_runtime_owner_fixture(&db, "fallback", "user-1").await;
    let generated = GeneratedChapterResult {
        chapter_id: task.current_chapter_id.clone().unwrap(),
        chapter_number: 3,
        ..Default::default()
    };
    let plan = BatchGenerationAnalysisAttemptPlan::from_generated_result(&generated, 0);
    assert!(matches!(
        plan.persist_started(&db, &attempt_for_task(&task))
            .await
            .unwrap(),
        AnalysisStart::Run(None)
    ));
    let snapshot = super::load_chapter_generation_snapshot(&db, &task.id)
        .await
        .unwrap()
        .unwrap();
    let state = snapshot.workflow_runtime_state.unwrap();
    assert_eq!(state["last_event"], "analysis_started");
    assert!(state["analysis_task_id"].is_null());
}

#[tokio::test]
async fn rejected_analysis_start_rolls_back_the_prepared_task() {
    use crate::models::analysis_task;
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan) = seed_analysis_start(&db).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap().unwrap();
    db.execute_unprepared(
        "CREATE TRIGGER reject_start BEFORE UPDATE ON batch_generation_snapshots
         WHEN json_extract(NEW.workflow_runtime_state, '$.last_event') = 'analysis_started'
         BEGIN SELECT RAISE(ABORT, 'analysis start rejected'); END",
    )
    .await
    .unwrap();
    assert!(plan
        .persist_started(&db, &attempt_for_task(&task))
        .await
        .is_err());
    assert_eq!(snapshot().await.unwrap().unwrap(), before);
    assert_eq!(
        analysis_task::Entity::find().all(&db).await.unwrap().len(),
        0
    );
}

#[tokio::test]
async fn analysis_insert_failure_keeps_the_direct_analysis_fallback() {
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan) = seed_analysis_start(&db).await;
    db.execute_unprepared(
        "CREATE TRIGGER reject_insert BEFORE INSERT ON analysis_tasks
         BEGIN SELECT RAISE(ABORT, 'analysis task rejected'); END",
    )
    .await
    .unwrap();
    assert!(matches!(
        plan.persist_started(&db, &attempt_for_task(&task))
            .await
            .unwrap(),
        AnalysisStart::Run(None)
    ));
    let state = super::load_chapter_generation_snapshot(&db, &task.id)
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(state["last_event"], "analysis_started");
    assert!(state["analysis_task_id"].is_null());
}

async fn analysis_task_db() -> (DatabaseConnection, batch_generation_task::Model) {
    let db = crate::services::chapters::test_support::task_db().await;
    let task = seed_cancel_runtime_owner_fixture(&db, "task-3", "user-1").await;
    let backend = db.get_database_backend();
    db.execute(backend.build(
        &Schema::new(backend).create_table_from_entity(crate::models::plot_analysis::Entity),
    ))
    .await
    .unwrap();
    (db, task)
}

#[tokio::test]
async fn batch_quality_projections_preserve_thresholds_and_history_shape() {
    use crate::services::chapters::analysis::runtime::persistence_owner::build_plot_analysis_active_model;
    let (db, _) = analysis_task_db().await;
    let chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    let mut analysis = build_plot_analysis_active_model(
        &chapter,
        &json!({"hooks":[{}],"scores":{"overall":8.0,"pacing":8.0,"engagement":8.0}}),
        chrono::Utc::now().naive_utc(),
    )
    .insert(&db)
    .await
    .unwrap();
    analysis.analysis_report = Some("保留本章线索".into());
    let summary =
        super::build_current_chapter_quality_summary_from_plot_analysis(&analysis).unwrap();
    let metrics =
        super::build_current_chapter_latest_quality_metrics_from_plot_analysis(&analysis, &summary);
    assert_eq!(summary["quality_gate"], metrics["quality_gate"]);
    assert_eq!(summary["quality_gate"]["decision"], "passed");
    assert_eq!(summary["repair_guidance"], metrics["repair_guidance"]);
    let guidance = &summary["repair_guidance"];
    assert_eq!(guidance["weakest_metric_key"], "pacing");
    assert_eq!(guidance["focus_areas"], json!([]));
    assert_eq!(guidance["preserve_strengths"], json!(["钩子密度"]));
    assert_eq!(guidance["summary"], "保留本章线索");
    let recent = &summary["quality_runtime_context"]["recent_metrics"][0];
    assert_eq!(recent["quality_gate"], metrics["quality_gate"]);
    assert!(recent["repair_guidance"]
        .get("weakest_metric_key")
        .is_none());
    assert_eq!(metrics["coherence_score"], Value::Null);
    analysis.overall_quality_score = None;
    assert!(super::build_current_chapter_quality_summary_from_plot_analysis(&analysis).is_none());
}

async fn seed_analysis_result(
    db: &DatabaseConnection,
    retry_count: i32,
) -> (
    batch_generation_task::Model,
    BatchGenerationAnalysisAttemptPlan,
    chapter::Model,
    crate::models::analysis_task::Model,
) {
    use crate::models::{analysis_task, generation_history, plot_analysis, story_memory};
    use sea_orm::IntoActiveModel;
    let (task, mut plan) = seed_analysis_start(db).await;
    let backend = db.get_database_backend();
    let schema = Schema::new(backend);
    for table in [
        schema.create_table_from_entity(plot_analysis::Entity),
        schema.create_table_from_entity(story_memory::Entity),
        schema.create_table_from_entity(generation_history::Entity),
    ] {
        db.execute(backend.build(&table)).await.unwrap();
    }
    let attempt = attempt_for_task(&task);
    let chapter = chapter::Entity::find_by_id(attempt.chapter_id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    plan.generated_result.content = chapter.content.clone().unwrap();
    plan.generated_result.content_applied = true;
    plan.analysis_retry_count = retry_count;
    plan.generated_result.chapter_status = chapter.status.clone();
    plan.generated_result = crate::services::chapters::generation::history_persistence::persistence_owner::persist_generation_attempt(
        db, &chapter, "prompt".into(), plan.generated_result, None, None, GenerationAttempt::Batch(&attempt)
    ).await.unwrap();
    let chapter = chapter::Entity::find_by_id(attempt.chapter_id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    if retry_count > 0 {
        // 模拟上一轮分析失败已提交的退避检查点。
        super::upsert_batch_generation_runtime_snapshot(
            db,
            &task.id,
            json!({
                "last_event": "analysis_retry",
                "analysis_retry_count": plan.analysis_retry_count,
                "analysis_started_chapter_id": chapter.id,
            }),
        )
        .await
        .unwrap();
    }
    let AnalysisStart::Run(Some(prepared)) = plan.persist_started(db, &attempt).await.unwrap()
    else {
        panic!("expected prepared analysis");
    };
    let mut child = analysis_task::Entity::find_by_id(prepared.task_id())
        .one(db)
        .await
        .unwrap()
        .unwrap()
        .into_active_model();
    child.status = Set("running".into());
    child.started_at = Set(Some(chrono::Utc::now().naive_utc()));
    let child = child.update(db).await.unwrap();
    (task, plan, chapter, child)
}

#[tokio::test]
async fn batch_analysis_without_commit_requires_current_start_for_publication() {
    let (db, task) = analysis_task_db().await;
    let attempt = attempt_for_task(&task);
    let generated = GeneratedChapterResult {
        chapter_id: attempt.chapter_id.into(),
        chapter_number: 3,
        ..Default::default()
    };
    let complete = |key| {
        BatchGenerationAnalysisAttemptPlan::resolve_result(
            &db,
            &attempt,
            &generated,
            key,
            Ok(json!({"status": "completed"})),
        )
    };
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    assert!(complete(analysis_key(None, 0)).await.is_err());
    assert_eq!(snapshot().await.unwrap(), before);
    seed_direct_analysis_checkpoint(&db, &task, 1).await;
    let started = snapshot().await.unwrap();
    for stale in [analysis_key(None, 0), analysis_key(Some("old-child"), 1)] {
        assert!(complete(stale).await.is_err());
        assert_eq!(snapshot().await.unwrap(), started);
    }
    complete(analysis_key(None, 1)).await.unwrap();
    let published = snapshot().await.unwrap();
    assert!(complete(analysis_key(None, 1)).await.is_err());
    assert_eq!(snapshot().await.unwrap(), published);
}

#[tokio::test]
async fn batch_analysis_without_commit_rejects_a_superseded_child_before_writing() {
    use crate::models::{analysis_task, plot_analysis};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, chapter, child) = seed_analysis_result(&db, 0).await;
    super::upsert_batch_generation_runtime_snapshot(
        &db,
        &task.id,
        json!({
            (super::chapter_commit::KEY): null, "analysis_task_id": "replacement"
        }),
    )
    .await
    .unwrap();
    let result = save_test_analysis(
        &db,
        &attempt_for_task(&task),
        &chapter,
        analysis_key(Some(&child.id), 0),
    )
    .await;
    assert_eq!(result.unwrap_err(), super::chapter_commit::STALE);
    assert!(plot_analysis::Entity::find()
        .all(&db)
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        analysis_task::Entity::find_by_id(&child.id)
            .one(&db)
            .await
            .unwrap(),
        Some(child)
    );
}

#[tokio::test]
async fn batch_analysis_late_retry_preserves_newer_attempt() {
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, _, child) = seed_analysis_result(&db, 2).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let result = BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt_for_task(&task),
        &plan.generated_result,
        analysis_key(Some(&child.id), 1),
        Err("late timeout".into()),
    )
    .await;
    assert_eq!(snapshot().await.unwrap(), before);
    assert!(matches!(
        result,
        Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Checkpoint)
    ));
}

#[tokio::test]
async fn batch_analysis_late_failure_preserves_committed_result() {
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let failure = BatchGenerationPostAnalysisTerminalPlan::on_failure(
        &chapter,
        &BatchGenerationStepProgress::new(task.completed_chapters, task.total_chapters),
        "late timeout".into(),
        analysis_key(Some(&child.id), 2),
    );
    save_test_analysis(
        &db,
        &attempt_for_task(&task),
        &chapter,
        analysis_key(Some(&child.id), 2),
    )
    .await
    .unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    failure
        .execute(&db, &task.id, task.current_retry_count)
        .await;
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(&db)
            .await
            .unwrap()
            .unwrap(),
        task
    );
    assert_eq!(snapshot().await.unwrap(), before);
}

#[tokio::test]
async fn batch_analysis_duplicate_retry_cannot_replace_running_child() {
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, _, _) = seed_analysis_result(&db, 2).await;
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let duplicate = plan.persist_started(&db, &attempt_for_task(&task)).await;
    assert!(duplicate.is_err());
    assert_eq!(snapshot().await.unwrap(), before);
    assert_eq!(
        crate::models::analysis_task::Entity::find()
            .all(&db)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn batch_analysis_failure_checks_identity_before_reporting_content_conflict() {
    use super::chapter_commit::{CHANGED, KEY, STALE};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let attempt = attempt_for_task(&task);
    let mut edited: chapter::ActiveModel = chapter.clone().into();
    edited.updated_at = Set(Some(
        chapter.updated_at.unwrap() + chrono::Duration::seconds(1),
    ));
    let edited = edited.update(&db).await.unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    let fail = |id: Option<&str>| {
        BatchGenerationPostAnalysisTerminalPlan::on_failure(
            &chapter,
            &BatchGenerationStepProgress::new(task.completed_chapters, task.total_chapters),
            "timeout".into(),
            analysis_key(id, plan.analysis_retry_count),
        )
    };
    for id in [None, Some("previous-child")] {
        fail(id)
            .execute(&db, &task.id, task.current_retry_count)
            .await;
        assert_eq!(snapshot().await.unwrap(), before);
    }
    let mut outdated = chapter.clone();
    outdated.content = Some("旧回调的正文".into());
    assert_eq!(
        save_test_analysis(
            &db,
            &attempt,
            &outdated,
            analysis_key(Some("previous-child"), 2)
        )
        .await
        .unwrap_err(),
        STALE
    );
    fail(Some(&child.id))
        .execute(&db, &task.id, task.current_retry_count)
        .await;
    let failed = batch_generation_task::Entity::find_by_id(&task.id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.failed_chapters[0]["error"], CHANGED);
    assert_eq!(failed.current_retry_count, task.current_retry_count);
    let state = snapshot()
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(
        state[KEY],
        before.unwrap().workflow_runtime_state.unwrap()[KEY]
    );
    assert_eq!(
        chapter::Entity::find_by_id(&chapter.id)
            .one(&db)
            .await
            .unwrap(),
        Some(edited)
    );
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_batch_analysis_failure_waits_for_result_commit() {
    use crate::services::chapters::analysis::runtime::persistence_owner::write_chapter_analysis_result;
    use crate::services::chapters::content_digest::chapter_content_digest;
    use sea_orm::TransactionTrait;
    use tokio::time::{timeout, Duration};

    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let key = analysis_key(Some(&child.id), plan.analysis_retry_count);
    let attempt = attempt_for_task(&task).for_analysis(&key);
    let result = db.begin().await.unwrap();
    write_chapter_analysis_result(
        &result,
        &task.user_id,
        &chapter,
        Some((&child).try_into().unwrap()),
        &chapter_content_digest(chapter.content.as_deref().unwrap()),
        &json!({"scores":{"overall":7.5}}),
        GenerationAttempt::Batch(&attempt),
    )
    .await
    .unwrap();
    let failure = BatchGenerationPostAnalysisTerminalPlan::on_failure(
        &chapter,
        &BatchGenerationStepProgress::new(task.completed_chapters, task.total_chapters),
        "late timeout".into(),
        analysis_key(Some(&child.id), plan.analysis_retry_count),
    )
    .execute(&db, &task.id, task.current_retry_count);
    let retry_plan = retry_plan_for_running_task();
    let retry = retry_plan.persist(
        &db,
        &task.id,
        RetryCause::Quality(json!({"phase":"repair_pending"})),
    );
    let generic = retry_plan.persist(&db, &task.id, RetryCause::Generation(Some(&chapter.id)));
    let model = GenerationAttempt::Batch(&attempt).wait_for_model::<()>(&db, async {
        panic!("结果已关联，不允许重复分析")
    });
    tokio::pin!(failure, retry, generic, model);
    assert!(timeout(Duration::from_millis(250), &mut model)
        .await
        .is_err());
    assert!(timeout(Duration::from_millis(250), &mut failure)
        .await
        .is_err());
    assert!(timeout(Duration::from_millis(250), &mut retry)
        .await
        .is_err());
    assert!(timeout(Duration::from_millis(250), &mut generic)
        .await
        .is_err());
    result.commit().await.unwrap();
    // 锁释放后同时推进所有等待者，避免先等队尾时，队首 future 无法释放任务锁。
    let (_, quality_result, generic_result, model_result) =
        timeout(Duration::from_secs(5), async {
            tokio::join!(failure, retry, generic, model)
        })
        .await
        .unwrap();
    assert_eq!(quality_result, Err(super::chapter_commit::STALE.into()));
    assert_eq!(generic_result, Err(super::chapter_commit::STALE.into()));
    assert_eq!(model_result, Err(super::chapter_commit::STALE.into()));
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(&db)
            .await
            .unwrap(),
        Some(task.clone())
    );
    assert!(matches!(
        plan.persist_started(&db, &attempt).await.unwrap(),
        AnalysisStart::Restored(_)
    ));
}

async fn save_test_analysis(
    db: &DatabaseConnection,
    attempt: &super::chapter_commit::ChapterAttempt<'_>,
    chapter: &chapter::Model,
    key: AnalysisAttemptKey,
) -> Result<Value, String> {
    use crate::services::chapters::analysis::analyze::AnalysisTaskClaim;
    use crate::services::chapters::analysis::runtime::persistence_owner::persist_chapter_analysis_result;
    use crate::services::chapters::content_digest::chapter_content_digest;
    let claim = if let Some(id) = key.task_id.as_deref() {
        // 旧检查点可能引用已经消失的子任务，仍要走批次执行权校验。
        let child = crate::models::analysis_task::Entity::find_by_id(id)
            .one(db)
            .await
            .unwrap();
        Some(AnalysisTaskClaim {
            id,
            started_at: child.and_then(|row| row.started_at).unwrap_or_default(),
        })
    } else {
        None
    };
    persist_chapter_analysis_result(
        db,
        attempt.user_id,
        chapter,
        claim,
        &chapter_content_digest(chapter.content.as_deref().unwrap()),
        &json!({"scores":{"overall":7.5}}),
        GenerationAttempt::Batch(&attempt.for_analysis(&key)),
    )
    .await
}

#[tokio::test]
async fn batch_analysis_rejects_stale_attempt_and_rolls_back_link_failure() {
    use crate::models::{analysis_task, plot_analysis, story_memory};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let mut attempt = attempt_for_task(&task);
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    attempt.retry += 1;
    assert_eq!(
        save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
            .await
            .unwrap_err(),
        super::chapter_commit::STALE
    );
    attempt.retry -= 1;
    assert_eq!(
        save_test_analysis(&db, &attempt, &chapter, analysis_key(None, 2))
            .await
            .unwrap_err(),
        super::chapter_commit::STALE
    );
    db.execute_unprepared(
        "CREATE TRIGGER reject_link BEFORE UPDATE ON batch_generation_snapshots
         WHEN json_extract(NEW.workflow_runtime_state, '$.batch_chapter_commit_v1.analysis.id') IS NOT NULL
         BEGIN SELECT RAISE(ABORT, 'link rejected'); END"
    ).await.unwrap();
    assert!(
        save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
            .await
            .unwrap_err()
            .contains("link rejected")
    );
    assert_eq!(snapshot().await.unwrap(), before);
    assert_eq!(
        analysis_task::Entity::find().one(&db).await.unwrap(),
        Some(child.clone())
    );
    assert!(plot_analysis::Entity::find()
        .all(&db)
        .await
        .unwrap()
        .is_empty());
    assert!(story_memory::Entity::find()
        .all(&db)
        .await
        .unwrap()
        .is_empty());
    let mut changed: chapter::ActiveModel = chapter.clone().into();
    changed.content = Set(Some("用户改写".into()));
    changed.update(&db).await.unwrap();
    let result =
        save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2)).await;
    assert_eq!(result.as_ref().unwrap_err(), super::chapter_commit::CHANGED);
    assert!(matches!(
        BatchGenerationAnalysisAttemptPlan::resolve_result(
            &db,
            &attempt,
            &plan.generated_result,
            analysis_key(Some(&child.id), plan.analysis_retry_count),
            result,
        )
        .await,
        Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Analysis { message, key })
            if message == super::chapter_commit::CHANGED && key == analysis_key(Some(&child.id), plan.analysis_retry_count)
    ));
    assert!(matches!(
        plan.persist_started(&db, &attempt).await,
        Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Changed)
    ));
    assert_eq!(snapshot().await.unwrap(), before);
}

#[tokio::test]
async fn batch_analysis_rejects_same_text_revision_before_writing() {
    use crate::models::{analysis_task, generation_history, plot_analysis};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let attempt = attempt_for_task(&task);
    let history = generation_history::Entity::find().one(&db).await.unwrap();
    let mut changed: chapter::ActiveModel = chapter.clone().into();
    changed.updated_at = Set(Some(
        chapter.updated_at.unwrap() + chrono::Duration::seconds(1),
    ));
    let edited = changed.update(&db).await.unwrap();

    assert_eq!(
        save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
            .await
            .unwrap_err(),
        super::chapter_commit::CHANGED
    );
    assert!(matches!(
        plan.persist_started(&db, &attempt).await,
        Err(super::follow_up_analysis_owner::FollowUpAnalysisError::Changed)
    ));
    assert_batch_commit_retained(&db, &task, &edited, super::chapter_commit::STALE).await;
    assert_eq!(
        generation_history::Entity::find().one(&db).await.unwrap(),
        history
    );
    assert_eq!(
        analysis_task::Entity::find().one(&db).await.unwrap(),
        Some(child)
    );
    assert!(plot_analysis::Entity::find()
        .one(&db)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn broken_analysis_link_is_rejected_before_requeue() {
    use crate::models::plot_analysis;
    use crate::services::chapters::batch_generation::resume_task_command::{
        resume_task_command_owner::prepare_owned_batch_generation_resume,
        PrepareOwnedBatchGenerationResumeError, ResumeBatchGenerationDomainError,
    };
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, chapter, child) = seed_analysis_result(&db, 2).await;
    let task = seed_analysis_resume(&db, task).await;
    save_test_analysis(
        &db,
        &attempt_for_task(&task),
        &chapter,
        analysis_key(Some(&child.id), 2),
    )
    .await
    .unwrap();
    let mut active: batch_generation_task::ActiveModel = task.clone().into();
    active.status = Set("failed".to_owned());
    let failed = active.update(&db).await.unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let original = snapshot()
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    let key = super::chapter_commit::KEY;
    let prepare = || {
        prepare_owned_batch_generation_resume(
            &db,
            &task.id,
            &task.user_id,
            test_candidate_gateway_config(),
        )
    };
    prepare()
        .await
        .expect("valid linked analysis should resume");
    let mut legacy = original[key].clone();
    for field in ["analysis", "history_id", "task_id"] {
        legacy.as_object_mut().unwrap().remove(field);
    }
    super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(key):legacy}))
        .await
        .unwrap();
    prepare()
        .await
        .expect("historical commit without an analysis link should resume");
    for (field, value) in [
        ("history_id", json!("missing")),
        ("history_id", Value::Null),
        ("task_id", json!("another-batch")),
        ("quality_gate_action", json!(false)),
    ] {
        let mut commit = original[key].clone();
        commit[field] = value;
        super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(key):commit}))
            .await
            .unwrap();
        let before = snapshot().await.unwrap();
        assert!(
            matches!(
                prepare().await,
                Err(PrepareOwnedBatchGenerationResumeError::Domain(
                    ResumeBatchGenerationDomainError::PrerequisitesBlocked(_)
                ))
            ),
            "{field}"
        );
        assert_eq!(snapshot().await.unwrap(), before);
    }
    for (field, value) in [
        ("id", json!("missing")),
        ("project_id", json!("wrong")),
        ("retry_count", json!(-1)),
        ("published", Value::Null),
    ] {
        let mut commit = original[key].clone();
        commit["analysis"][field] = value;
        super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(key):commit}))
            .await
            .unwrap();
        let before = snapshot().await.unwrap();
        let error = prepare().await.unwrap_err();
        assert_eq!(
            error,
            PrepareOwnedBatchGenerationResumeError::Domain(
                ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint
            ),
            "{field}"
        );
        assert_eq!(snapshot().await.unwrap(), before);
    }
    super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(key):original[key]}))
        .await
        .unwrap();
    let mut row: plot_analysis::ActiveModel = plot_analysis::Entity::find()
        .one(&db)
        .await
        .unwrap()
        .unwrap()
        .into();
    row.source_content_digest = Set(Some("different-body".into()));
    row.update(&db).await.unwrap();
    let before = snapshot().await.unwrap();
    assert_eq!(
        prepare().await.unwrap_err(),
        PrepareOwnedBatchGenerationResumeError::Domain(
            ResumeBatchGenerationDomainError::InvalidBusinessCheckpoint
        )
    );
    assert_eq!(snapshot().await.unwrap(), before);
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(&db)
            .await
            .unwrap(),
        Some(failed)
    );
}

#[tokio::test]
async fn batch_analysis_never_replays_or_accepts_a_broken_result_link() {
    use super::chapter_commit::KEY;
    use crate::models::{analysis_task, plot_analysis};
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let attempt = attempt_for_task(&task);
    let result = save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
        .await
        .unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let commit = snapshot()
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap()[KEY]
        .clone();
    for published in [false, true] {
        for (key, value) in [
            ("id", json!("missing")),
            ("retry_count", json!(3)),
            ("project_id", json!("other")),
        ] {
            let mut broken = commit.clone();
            broken["analysis"]["published"] = json!(published);
            broken["analysis"][key] = value;
            super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(KEY):broken}))
                .await
                .unwrap();
            let before = snapshot().await.unwrap();
            assert!(
                plan.persist_started(&db, &attempt).await.is_err(),
                "{key} published={published}"
            );
            assert_eq!(snapshot().await.unwrap(), before);
        }
    }
    let mut row: plot_analysis::ActiveModel = plot_analysis::Entity::find()
        .one(&db)
        .await
        .unwrap()
        .unwrap()
        .into();
    row.source_content_digest = Set(Some("stale".into()));
    row.update(&db).await.unwrap();
    super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(KEY):commit}))
        .await
        .unwrap();
    assert!(BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt,
        &plan.generated_result,
        analysis_key(Some(&child.id), 2),
        Ok(result)
    )
    .await
    .is_err());
    assert!(plan.persist_started(&db, &attempt).await.is_err());
    assert_eq!(
        analysis_task::Entity::find().all(&db).await.unwrap().len(),
        1
    );
}

#[tokio::test]
async fn batch_analysis_recovery_publishes_only_the_linked_result_once() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_analysis_result_recovery(&db).await;
}

#[tokio::test]
#[ignore = "requires MUMU_R3_POSTGRES_URL for a fresh isolated PostgreSQL database"]
async fn postgres_batch_analysis_result_recovery() {
    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    assert_analysis_result_recovery(&db).await;
}

#[tokio::test]
#[ignore = "requires a fresh isolated PostgreSQL database"]
async fn postgres_batch_terminal_waits_for_same_text_edit() {
    use sea_orm::TransactionTrait;
    use tokio::time::{timeout, Duration};

    let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
        .await
        .unwrap();
    crate::services::chapters::test_support::create_task_tables(&db).await;
    let (task, plan, chapter, child) = seed_analysis_result(&db, 2).await;
    let attempt = attempt_for_task(&task);
    let result = save_test_analysis(&db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
        .await
        .unwrap();
    BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt,
        &plan.generated_result,
        analysis_key(Some(&child.id), plan.analysis_retry_count),
        Ok(result),
    )
    .await
    .unwrap();
    let before = super::load_chapter_generation_snapshot(&db, &task.id)
        .await
        .unwrap();

    // 用户提交的新版本和生成正文完全相同。终态必须等待行锁，不能用先前的摘要通过。
    let edit = db.begin().await.unwrap();
    let mut active: chapter::ActiveModel = chapter.clone().into();
    active.updated_at = Set(Some(
        chapter.updated_at.unwrap() + chrono::Duration::seconds(1),
    ));
    let edited = active.update(&edit).await.unwrap();
    let finish = super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&chapter, 2, 3, 0)
        .persist(&db, &task.id);
    tokio::pin!(finish);
    assert!(timeout(Duration::from_millis(250), &mut finish)
        .await
        .is_err());
    edit.commit().await.unwrap();
    assert_eq!(
        timeout(Duration::from_secs(5), finish).await.unwrap(),
        Err(super::chapter_commit::CHANGED.into())
    );
    assert_eq!(
        super::load_chapter_generation_snapshot(&db, &task.id)
            .await
            .unwrap(),
        before
    );
    assert_batch_commit_retained(&db, &task, &edited, super::chapter_commit::CHANGED).await;
}

async fn assert_batch_commit_retained(
    db: &DatabaseConnection,
    task: &batch_generation_task::Model,
    chapter: &chapter::Model,
    expected_error: &str,
) {
    let before = super::load_chapter_generation_snapshot(db, &task.id)
        .await
        .unwrap();
    let success = super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(chapter, 2, 3, 0);
    assert_eq!(
        success.persist(db, &task.id).await,
        Err(expected_error.into())
    );
    assert_eq!(
        retry_plan_for_running_task()
            .persist(
                db,
                &task.id,
                RetryCause::Quality(json!({"phase":"repair_pending"}))
            )
            .await,
        Err(expected_error.into())
    );
    assert_eq!(
        super::load_chapter_generation_snapshot(db, &task.id)
            .await
            .unwrap(),
        before
    );
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(db)
            .await
            .unwrap()
            .as_ref(),
        Some(task)
    );
}

async fn assert_analysis_result_recovery(db: &DatabaseConnection) {
    use super::chapter_commit::KEY;
    use crate::models::analysis_task;
    use crate::services::chapters::analysis::runtime::persistence_owner::build_plot_analysis_active_model;
    let (task, mut plan, chapter, child) = seed_analysis_result(db, 2).await;
    let attempt = attempt_for_task(&task);
    let snapshot = || super::load_chapter_generation_snapshot(db, &task.id);
    use crate::models::generation_history;
    let original = generation_history::Entity::find()
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let mut newer: generation_history::ActiveModel = original.clone().into();
    newer.id = Set("same-body-newer".into());
    newer.created_at = Set(Some(
        original.created_at.unwrap() + chrono::Duration::seconds(1),
    ));
    let newer = newer.insert(db).await.unwrap();
    let result = save_test_analysis(db, &attempt, &chapter, analysis_key(Some(&child.id), 2))
        .await
        .unwrap();
    assert_eq!(
        generation_history::Entity::find_by_id(&newer.id)
            .one(db)
            .await
            .unwrap(),
        Some(newer)
    );
    let scored = generation_history::Entity::find_by_id(&original.id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let payload: Value =
        serde_json::from_str(scored.generated_content.as_deref().unwrap()).unwrap();
    assert_eq!(payload["quality_metrics"]["overall_score"], 7.5);
    let pending = snapshot().await.unwrap().unwrap();
    assert_eq!(
        pending.workflow_runtime_state.as_ref().unwrap()[KEY]["history_id"],
        original.id
    );
    let link = &pending.workflow_runtime_state.as_ref().unwrap()[KEY]["analysis"];
    assert_eq!(link["id"], result["analysis"]["id"]);
    assert_eq!(link["published"], false);
    assert_eq!(link["retry_count"], 2);
    assert_batch_commit_retained(db, &task, &chapter, super::chapter_commit::STALE).await;
    // 经过真实终态入口时，未发布结果不能被转换为正文冲突失败。
    let terminal = BatchGenerationPostAnalysisTerminalPlan::on_success(
        &chapter,
        &BatchGenerationStepProgress::new(task.completed_chapters, task.total_chapters),
        None,
    );
    terminal
        .execute(db, &task.id, task.current_retry_count)
        .await;
    assert_eq!(snapshot().await.unwrap().unwrap(), pending);
    assert_eq!(
        batch_generation_task::Entity::find_by_id(&task.id)
            .one(db)
            .await
            .unwrap()
            .as_ref(),
        Some(&task)
    );
    // ID 相同也不能接受缺失正文来源和章节信息的回调。
    assert!(BatchGenerationAnalysisAttemptPlan::resolve_result(
        db,
        &attempt,
        &plan.generated_result,
        analysis_key(Some(&child.id), 2),
        Ok(json!({"analysis":{"id":link["id"]}}))
    )
    .await
    .is_err());
    assert_eq!(snapshot().await.unwrap().unwrap(), pending);
    // 即时返回的旧轮次不能发布新结果，稍后恢复仍由凭据决定轮次。
    assert!(BatchGenerationAnalysisAttemptPlan::resolve_result(
        db,
        &attempt,
        &plan.generated_result,
        analysis_key(Some(&child.id), 1),
        Ok(result.clone())
    )
    .await
    .is_err());
    assert_eq!(snapshot().await.unwrap().unwrap(), pending);
    assert_eq!(
        analysis_task::Entity::find_by_id(&child.id)
            .one(db)
            .await
            .unwrap()
            .unwrap()
            .status,
        "completed"
    );
    if db.get_database_backend() == sea_orm::DbBackend::Sqlite {
        db.execute_unprepared(
            "CREATE TRIGGER reject_completion BEFORE UPDATE ON batch_generation_snapshots
             WHEN json_extract(NEW.workflow_runtime_state, '$.last_event') = 'analysis_completed'
             AND json_extract(OLD.workflow_runtime_state, '$.last_event') = 'analysis_started'
             BEGIN SELECT RAISE(ABORT, 'completion rejected'); END",
        )
        .await
        .unwrap();
        assert!(BatchGenerationAnalysisAttemptPlan::resolve_result(
            db,
            &attempt,
            &plan.generated_result,
            analysis_key(Some(&child.id), 2),
            Ok(result)
        )
        .await
        .is_err());
        assert_eq!(snapshot().await.unwrap().unwrap(), pending);
    }
    // 后续另一个分析得到高分，恢复仍应保留本批次原始低分和修复决策。
    build_plot_analysis_active_model(
        &chapter,
        &json!({"scores":{"overall":9.5}}),
        chrono::Utc::now().naive_utc() + chrono::Duration::seconds(1),
    )
    .insert(db)
    .await
    .unwrap();
    super::upsert_batch_generation_runtime_snapshot(db, &task.id, json!({"last_event":"resumed"}))
        .await
        .unwrap();
    plan.analysis_retry_count = 0;
    assert!(matches!(
        plan.persist_started(db, &attempt).await.unwrap(),
        AnalysisStart::Restored(Some(_))
    ));
    let saved = snapshot().await.unwrap().unwrap();
    let state = saved.workflow_runtime_state.as_ref().unwrap();
    assert_eq!(state["last_event"], "analysis_completed");
    assert_eq!(state["analysis_retry_count"], 2);
    assert_eq!(state[KEY]["analysis"]["published"], true);
    assert_eq!(
        saved.latest_quality_metrics.as_ref().unwrap()["overall_score"],
        7.5
    );
    assert_eq!(
        saved.latest_quality_metrics.as_ref().unwrap()["quality_gate"]["decision"],
        "auto_repair"
    );
    assert!(matches!(
        plan.persist_started(db, &attempt).await.unwrap(),
        AnalysisStart::Restored(None)
    ));
    assert_eq!(snapshot().await.unwrap().unwrap(), saved);
    assert_eq!(
        analysis_task::Entity::find().all(db).await.unwrap().len(),
        1
    );

    use crate::models::{plot_analysis, project};
    let mut owner: project::ActiveModel = project::Entity::find_by_id(&task.project_id)
        .one(db)
        .await
        .unwrap()
        .unwrap()
        .into();
    owner.user_id = Set("new-owner".into());
    let mut owner: project::ActiveModel = owner.update(db).await.unwrap().into();
    assert_batch_commit_retained(db, &task, &chapter, super::chapter_commit::CHANGED).await;
    owner.user_id = Set(task.user_id.clone());
    owner.update(db).await.unwrap();

    let mut linked: plot_analysis::ActiveModel =
        plot_analysis::Entity::find_by_id(link["id"].as_str().unwrap())
            .one(db)
            .await
            .unwrap()
            .unwrap()
            .into();
    let digest = linked.source_content_digest.clone();
    linked.source_content_digest = Set(Some("changed".into()));
    let mut linked: plot_analysis::ActiveModel = linked.update(db).await.unwrap().into();
    assert_batch_commit_retained(db, &task, &chapter, super::chapter_commit::CHANGED).await;
    linked.source_content_digest = Set(digest.unwrap());
    linked.update(db).await.unwrap();
    super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(&chapter, 2, 3, 0)
        .persist(db, &task.id)
        .await
        .unwrap();
    assert!(snapshot()
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap()[KEY]
        .is_null());
}

#[tokio::test]
async fn batch_analysis_direct_fallback_links_and_publishes_without_a_child() {
    use super::chapter_commit::KEY;
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, mut plan, chapter, earlier_child) = seed_analysis_result(&db, 0).await;
    let attempt = attempt_for_task(&task);
    let super::BatchGenerationAnalysisRoutingPlan::Retry {
        retry_snapshot,
        next_retry_count,
        ..
    } = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        chapter.chapter_number,
        "timeout".into(),
        0,
    )
    else {
        panic!("expected retry")
    };
    let key = analysis_key(Some(&earlier_child.id), 0);
    let snapshot = || super::load_chapter_generation_snapshot(&db, &task.id);
    let before = snapshot().await.unwrap();
    for wrong in [
        analysis_key(None, 0),
        analysis_key(Some("previous-child"), 0),
    ] {
        assert_eq!(
            attempt
                .persist_analysis_retry(&db, &wrong, retry_snapshot.clone())
                .await,
            Err(super::chapter_commit::STALE.into())
        );
        assert_eq!(snapshot().await.unwrap(), before);
    }
    attempt
        .persist_analysis_retry(&db, &key, retry_snapshot.clone())
        .await
        .unwrap();
    let retry = snapshot().await.unwrap();
    assert_eq!(
        attempt
            .persist_analysis_retry(&db, &key, retry_snapshot)
            .await,
        Err(super::chapter_commit::STALE.into())
    );
    assert!(plan.persist_started(&db, &attempt).await.is_err());
    assert_eq!(snapshot().await.unwrap(), retry);
    plan.analysis_retry_count = next_retry_count;
    db.execute_unprepared(
        "CREATE TRIGGER reject_insert BEFORE INSERT ON analysis_tasks
         BEGIN SELECT RAISE(ABORT, 'force direct analysis'); END",
    )
    .await
    .unwrap();
    assert!(matches!(
        plan.persist_started(&db, &attempt).await.unwrap(),
        AnalysisStart::Run(None)
    ));
    assert_eq!(
        save_test_analysis(&db, &attempt, &chapter, analysis_key(None, 0))
            .await
            .unwrap_err(),
        super::chapter_commit::STALE
    );
    let result = save_test_analysis(
        &db,
        &attempt,
        &chapter,
        analysis_key(None, next_retry_count),
    )
    .await
    .unwrap();
    let id = result["analysis"]["id"].clone();
    BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt,
        &plan.generated_result,
        analysis_key(None, next_retry_count),
        Ok(result),
    )
    .await
    .unwrap();
    let snapshot = super::load_chapter_generation_snapshot(&db, &task.id)
        .await
        .unwrap()
        .unwrap();
    let state = snapshot.workflow_runtime_state.unwrap();
    assert_eq!(state[KEY]["analysis"]["id"], id);
    assert_eq!(state[KEY]["analysis"]["published"], true);
    assert!(state["analysis_task_id"].is_null());
    assert_eq!(
        crate::models::analysis_task::Entity::find()
            .all(&db)
            .await
            .unwrap(),
        vec![earlier_child]
    );
}

#[tokio::test]
async fn batch_analysis_uses_its_own_result_even_after_a_newer_review() {
    use crate::services::chapters::analysis::runtime::persistence_owner::build_plot_analysis_active_model;
    let (db, task) = analysis_task_db().await;
    seed_direct_analysis_checkpoint(&db, &task, 0).await;
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = "chapter-cancel-3".into();
    chapter.project_id = "project-cancel-db-smoke".into();
    let generated = GeneratedChapterResult {
        chapter_id: chapter.id.clone(),
        chapter_number: 3,
        content: "正文".into(),
        ..Default::default()
    };
    let now = chrono::Utc::now().naive_utc();
    let mut own = build_plot_analysis_active_model(&chapter, &json!({}), now);
    own.overall_quality_score = Set(Some(7.9));
    own.pacing_score = Set(Some(7.5));
    own.engagement_score = Set(Some(8.0));
    own.coherence_score = Set(Some(8.5));
    own.suggestions = Set(Some(json!(["  调整节奏 ", "", "二", "三", "四", "五"])));
    let own = own.insert(&db).await.unwrap();
    let mut other =
        build_plot_analysis_active_model(&chapter, &json!({}), now + chrono::Duration::seconds(1));
    other.overall_quality_score = Set(Some(9.5));
    other.insert(&db).await.unwrap();

    let before = super::load_chapter_generation_snapshot(&db, "task-3")
        .await
        .unwrap();
    let mut wrong = own.clone();
    wrong.chapter_id = "unrelated".into();
    for invalid in [
        json!({"analysis":wrong}),
        json!({"analysis": {"id":"broken"}}),
    ] {
        assert!(super::BatchGenerationAnalysisAttemptPlan::resolve_result(
            &db,
            &attempt_for_task(&task),
            &generated,
            analysis_key(None, 0),
            Ok(invalid),
        )
        .await
        .is_err());
        assert_eq!(
            super::load_chapter_generation_snapshot(&db, "task-3")
                .await
                .unwrap(),
            before
        );
    }
    super::BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt_for_task(&task),
        &generated,
        analysis_key(None, 0),
        Ok(json!({"analysis":own})),
    )
    .await
    .unwrap();
    let saved = super::load_chapter_generation_snapshot(&db, "task-3")
        .await
        .unwrap()
        .unwrap();
    let metrics = saved.latest_quality_metrics.as_ref().unwrap();
    assert_eq!(metrics["overall_score"], 7.9);
    assert_eq!(metrics["quality_gate"]["decision"], "auto_repair");
    assert_eq!(metrics["repair_guidance"]["focus_areas"], json!(["节奏"]));
    assert_eq!(
        metrics["repair_guidance"]["preserve_strengths"],
        json!(["逻辑连贯"])
    );
    assert_eq!(
        metrics["repair_guidance"]["repair_targets"],
        json!(["调整节奏", "二", "三", "四"])
    );
    assert_eq!(metrics["repair_guidance"]["weakest_metric_key"], "pacing");
    assert_eq!(
        metrics["quality_runtime_context"]["source"],
        "plot_analysis"
    );
    assert_eq!(
        saved.workflow_runtime_state.unwrap()["last_event"],
        "analysis_completed"
    );
}

#[tokio::test]
async fn should_build_batch_generation_analysis_completion_persistence_plan() {
    let plan = super::BatchGenerationAnalysisCompletionPersistencePlan::from_generated_result(
        None,
        &GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 1234,
            ..Default::default()
        },
        Some(1),
        None,
    )
    .unwrap()
    .unwrap();

    assert_eq!(
        plan.completed_snapshot["analysis_task_message"],
        "第 3 章分析完成"
    );
    assert_eq!(plan.completed_snapshot["analysis_task_progress"], 100);
    assert_eq!(plan.completed_snapshot["analysis_retry_count"], 1);
    assert_eq!(plan.completed_snapshot["analysis_max_retries"], 3);
    assert!(plan.current_quality_snapshot.is_none());
}

#[tokio::test]
async fn should_resolve_batch_generation_analysis_attempt_success_to_completed_owner() {
    let (db, task) = analysis_task_db().await;
    seed_direct_analysis_checkpoint(&db, &task, 1).await;
    let generated_result = GeneratedChapterResult {
        chapter_id: task.current_chapter_id.clone().unwrap(),
        chapter_number: 3,
        title: "第三章".to_string(),
        content: "正文".to_string(),
        word_count: 1234,
        ..Default::default()
    };

    let resolution = super::BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt_for_task(&task),
        &generated_result,
        analysis_key(None, 1),
        Ok(json!({"status": "completed"})),
    )
    .await
    .expect("resolve analysis attempt");

    assert!(matches!(
        resolution,
        super::BatchGenerationAnalysisAttemptResolution::Completed(None)
    ));
    let state = super::load_chapter_generation_snapshot(&db, "task-3")
        .await
        .unwrap()
        .unwrap()
        .workflow_runtime_state
        .unwrap();
    assert_eq!(state["last_event"], "analysis_completed");
}

#[tokio::test]
async fn should_resolve_batch_generation_analysis_attempt_error_to_retry_owner() {
    let (db, task) = analysis_task_db().await;
    seed_direct_analysis_checkpoint(&db, &task, 1).await;
    let generated_result = GeneratedChapterResult {
        chapter_id: task.current_chapter_id.clone().unwrap(),
        chapter_number: 3,
        title: "第三章".to_string(),
        content: "正文".to_string(),
        word_count: 1234,
        ..Default::default()
    };

    let resolution = super::BatchGenerationAnalysisAttemptPlan::resolve_result(
        &db,
        &attempt_for_task(&task),
        &generated_result,
        analysis_key(None, 1),
        Err("analysis timeout".to_string()),
    )
    .await;

    assert!(matches!(
        resolution,
        Ok(super::BatchGenerationAnalysisAttemptResolution::Retry)
    ));
}

#[test]
fn should_keep_batch_generation_analysis_attempt_plan_owner_contract() {
    let generated_result = GeneratedChapterResult {
        chapter_id: "chapter-18-a".to_string(),
        chapter_number: 18,
        title: "第十八章".to_string(),
        content: "正文".to_string(),
        word_count: 2300,
        ..Default::default()
    };

    let owner = BatchGenerationAnalysisAttemptPlan::from_generated_result(&generated_result, 2);

    assert_eq!(owner.generated_result, generated_result);
    assert_eq!(owner.analysis_retry_count, 2);
}

#[test]
fn should_route_batch_generation_analysis_error_to_retry_owner() {
    let plan = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        6,
        "analysis timeout".to_string(),
        1,
    );

    assert!(matches!(
        plan,
        super::BatchGenerationAnalysisRoutingPlan::Retry {
            retry_snapshot,
            next_retry_count,
            wait_seconds,
        } if retry_snapshot["analysis_task_message"] == "第 6 章分析失败，准备重试"
            && retry_snapshot["last_event"] == "analysis_retry"
            && retry_snapshot["last_message"] == "第 6 章分析失败，准备重试"
            && retry_snapshot["progress"] == 85
            && retry_snapshot["phase"] == "parsing"
            && retry_snapshot["analysis_last_error"] == "analysis timeout"
            && next_retry_count == 2
            && wait_seconds == 4
    ));
}

#[test]
fn should_route_batch_generation_analysis_error_to_stop_owner_after_budget_exhausted() {
    let plan = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        6,
        "analysis timeout".to_string(),
        2,
    );

    assert!(matches!(
        plan,
        super::BatchGenerationAnalysisRoutingPlan::Stop { error_message }
            if error_message == "analysis timeout"
    ));
}

#[test]
fn should_stop_batch_generation_analysis_project_missing_without_retry() {
    let plan = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        6,
        "章节或项目已删除，无法继续分析".to_string(),
        0,
    );

    assert!(matches!(
        plan,
        super::BatchGenerationAnalysisRoutingPlan::Stop { error_message }
            if error_message == "章节或项目已删除，无法继续分析"
    ));
}

#[test]
fn should_stop_batch_generation_analysis_empty_chapter_without_retry() {
    let plan = super::BatchGenerationAnalysisRoutingPlan::from_analysis_error_message(
        6,
        "章节不存在或内容为空".to_string(),
        0,
    );

    assert!(matches!(
        plan,
        super::BatchGenerationAnalysisRoutingPlan::Stop { error_message }
            if error_message == "章节不存在或内容为空"
    ));
}

#[test]
fn should_format_project_missing_analysis_error_with_chinese_contract() {
    let message = super::format_analysis_error_message(
        &crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError::ProjectMissing,
    );

    assert_eq!(message, "章节或项目已删除，无法继续分析");
}

#[test]
fn should_build_quality_gate_blocked_runtime_state_patch_with_terminal_repair_payload() {
    let patch = build_quality_gate_blocked_runtime_state_patch_from_workflow_state(
        Some(&json!({
            "quality_metrics_summary": {
                "overall_score": 7.2,
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                }
            },
            "latest_quality_metrics": {
                "overall_score": 7.1,
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                }
            },
            "quality_metrics_history": [{
                "overall_score": 7.1,
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                }
            }],
            "quality_metrics_summary_state": {
                "scope": "batch",
                "chapter_count": 1,
                "first_overall_score": 7.1,
                "last_overall_score": 7.1,
                "recent_history": [{
                    "overall_score": 7.1,
                    "quality_gate": {
                        "status": "warning",
                        "decision": "auto_repair",
                        "label": "建议继续修复"
                    }
                }]
            },
            "quality_history_context": {
                "scope": "batch",
                "quality_gate_counts": {
                    "auto_repair": 1
                },
                "recent_manual_review_count": 0,
                "recent_auto_repair_count": 1,
                "recent_metrics": [{
                    "history_index": 0,
                    "overall_score": 7.2,
                    "quality_gate": {
                        "status": "warning",
                        "decision": "auto_repair",
                        "label": "建议继续修复"
                    }
                }]
            },
            "active_story_repair_payload": {
                "summary": "继续补强冲突",
                "quality_gate_decision": "auto_repair",
                "quality_gate_label": "建议继续修复",
                "phase": "repair_pending"
            }
        })),
        7,
        "自动修复预算已耗尽",
    );

    assert_eq!(patch["quality_gate_decision"], "manual_review");
    assert_eq!(patch["quality_gate_label"], "自动修复预算已耗尽");
    assert_eq!(patch["phase"], "quality_blocked");
    assert_eq!(
        patch["quality_metrics_summary"]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        patch["quality_metrics_summary"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        patch["quality_metrics_summary"]["quality_gate"]["label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["latest_quality_metrics"]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        patch["latest_quality_metrics"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        patch["latest_quality_metrics"]["quality_gate"]["label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["quality_metrics_history"][0]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        patch["quality_metrics_history"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        patch["quality_metrics_history"][0]["quality_gate"]["label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["quality_metrics_summary_state"]["recent_history"][0]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        patch["quality_metrics_summary_state"]["recent_history"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        patch["quality_metrics_summary_state"]["recent_history"][0]["quality_gate"]["label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["active_story_repair_payload"]["quality_gate_decision"],
        "manual_review"
    );
    assert_eq!(
        patch["active_story_repair_payload"]["quality_gate_label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["active_story_repair_payload"]["phase"],
        "quality_blocked"
    );
    assert_eq!(
        patch["quality_history_context"]["recent_metrics"][0]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        patch["quality_history_context"]["recent_metrics"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        patch["quality_history_context"]["recent_metrics"][0]["quality_gate"]["label"],
        "自动修复预算已耗尽"
    );
    assert_eq!(
        patch["quality_history_context"]["quality_gate_counts"]["manual_review"],
        1
    );
    assert!(patch["quality_history_context"]["quality_gate_counts"]
        .get("auto_repair")
        .is_none());
    assert_eq!(
        patch["quality_history_context"]["recent_manual_review_count"],
        1
    );
    assert_eq!(
        patch["quality_history_context"]["recent_auto_repair_count"],
        0
    );
}

#[test]
fn should_build_quality_gate_blocked_runtime_state_patch_from_summary_only_quality_context() {
    let patch = build_quality_gate_blocked_runtime_state_patch_from_workflow_state(
        Some(&json!({
            "batch_request_runtime_state": {
                "compat_options": {}
            },
            "quality_metrics_summary": {
                "overall_score": 84,
                "repair_guidance": {
                    "summary": "当前章节需要压缩说明"
                },
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                },
                "quality_runtime_context": {
                    "scope": "batch",
                    "recent_metrics": [
                        {
                            "overall_score": 84,
                            "quality_gate": {
                                "status": "warning",
                                "decision": "auto_repair",
                                "label": "建议继续修复"
                            }
                        },
                        {
                            "overall_score": 88,
                            "repair_guidance": {
                                "summary": "上一章总体稳定"
                            },
                            "quality_gate": {
                                "status": "passed",
                                "decision": "continue",
                                "label": "通过"
                            }
                        }
                    ]
                }
            },
            "active_story_repair_payload": {
                "summary": "继续补强冲突",
                "scope": "batch",
                "quality_gate_decision": "auto_repair",
                "quality_gate_label": "建议继续修复",
                "phase": "repair_pending"
            }
        })),
        11,
        "自动修复预算已耗尽",
    );

    assert_eq!(patch["quality_gate_decision"], "manual_review");
    assert_eq!(
        patch["quality_metrics_summary"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(patch["latest_quality_metrics"]["overall_score"], 84);
    assert_eq!(patch["quality_metrics_history"][0]["overall_score"], 88);
    assert_eq!(patch["quality_metrics_history"][1]["overall_score"], 84);
    assert_eq!(
        patch["quality_metrics_history"][1]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(patch["quality_metrics_summary_state"]["scope"], "batch");
    assert_eq!(patch["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(patch["quality_history_context"]["scope"], "batch");
    assert_eq!(
        patch["quality_history_context"]["quality_gate_counts"]["manual_review"],
        2
    );
    assert!(patch["quality_history_context"]["quality_gate_counts"]
        .get("auto_repair")
        .is_none());
    assert_eq!(
        patch["active_story_repair_payload"]["quality_gate_decision"],
        "manual_review"
    );
}

#[test]
fn should_build_batch_generation_runtime_driver_progression_contract() {
    assert_eq!(
        BatchGenerationRuntimeDriverProgression::Continue(BatchGenerationStepProgress::new(2, 5),),
        BatchGenerationRuntimeDriverProgression::Continue(BatchGenerationStepProgress::new(2, 5),)
    );
    assert_eq!(
        BatchGenerationRuntimeDriverProgression::Stop,
        BatchGenerationRuntimeDriverProgression::Stop
    );
    assert_eq!(
        BatchGenerationAttemptProgression::Retry(2),
        BatchGenerationAttemptProgression::Retry(2)
    );
    assert_eq!(
        BatchGenerationAttemptProgression::Driver(BatchGenerationRuntimeDriverProgression::Stop,),
        BatchGenerationAttemptProgression::Driver(BatchGenerationRuntimeDriverProgression::Stop,)
    );
}

#[test]
fn should_keep_batch_generation_step_call_contract_explicit() {
    let chapter_id = "chapter-3".to_string();
    let progress = BatchGenerationStepProgress::new(2, 5);

    assert_eq!(chapter_id, "chapter-3");
    assert_eq!(progress.completed, 2);
    assert_eq!(progress.total_chapters, 5);
}

#[test]
fn should_build_batch_generation_step_progress_contract() {
    let progress = BatchGenerationStepProgress::new(2, 5);
    let next = progress.advance();

    assert_eq!(progress.completed, 2);
    assert_eq!(progress.total_chapters, 5);
    assert_eq!(next.completed, 3);
    assert_eq!(next.total_chapters, 5);
}

#[test]
fn should_build_batch_generation_step_result_contract() {
    let chapter_model = chapter::Model {
        id: "chapter-4".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 4,
        title: "第四章".to_string(),
        content: None,
        summary: None,
        word_count: 0,
        status: "pending".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let next_progress = BatchGenerationStepProgress::new(2, 5).advance();
    let persistence_plan = super::BatchGenerationRuntimePersistencePlan::chapter_succeeded(
        &chapter_model,
        next_progress.completed,
        next_progress.total_chapters,
        0,
    );

    assert_eq!(
        BatchGenerationRuntimeDriverProgression::Continue(next_progress),
        BatchGenerationRuntimeDriverProgression::Continue(BatchGenerationStepProgress::new(3, 5),)
    );
    assert_eq!(
        persistence_plan.current_chapter_id.as_deref(),
        Some("chapter-4")
    );
    assert_eq!(persistence_plan.current_chapter_number, Some(4));
    assert_eq!(persistence_plan.completed_chapters, 3);
    assert_eq!(persistence_plan.total_chapters, 5);
    assert_eq!(persistence_plan.error_message, None);
    assert_eq!(persistence_plan.failed_chapter_entry, None);
}

#[test]
fn should_keep_batch_generation_runtime_public_start_owner_contract() {
    let runtime_input = BatchGenerationExecutionInput {
        user_id: "user-8".to_string(),
        chapter_ids: vec!["chapter-8".to_string(), "chapter-9".to_string()],
        target_word_count: 3600,
        compat_options: SingleChapterGenerationCompatOptions {
            enable_analysis: true,
            ..Default::default()
        },
        ai_config: AIConfig::default(),
        role_policy_context: None,
        candidate_gateway_config: test_candidate_gateway_config(),
    };

    let lifecycle =
        BatchGenerationRuntimeLifecyclePlan::from_execution_input(runtime_input.clone());
    let public_start = BatchGenerationRuntimeLifecyclePlan::from_execution_input(runtime_input);

    assert_eq!(lifecycle.session.user_id, "user-8");
    assert_eq!(lifecycle.session.target_word_count, 3600);
    assert!(lifecycle.session.compat_options.enable_analysis());
    assert_eq!(lifecycle.session.total_chapters, 2);
    assert_eq!(
        lifecycle.chapter_ids,
        vec!["chapter-8".to_string(), "chapter-9".to_string()]
    );
    assert_eq!(public_start.chapter_ids.len(), 2);
    assert_eq!(public_start.session.total_chapters, 2);
}

#[test]
fn should_keep_batch_generation_attempt_input_plan_owner_contract() {
    let provider_payload =
        crate::services::chapters::generation::prompt::PromptContextProviderPayload {
            characters_info: "[]".to_string(),
            chapter_careers: "[]".to_string(),
            recent_chapters_context: "前情".to_string(),
            previous_chapter_summary: "上章摘要".to_string(),
            foreshadow_reminders: "[]".to_string(),
            relevant_memories: "[]".to_string(),
            research_query: "夜航税卡".to_string(),
            research_assets: "[]".to_string(),
            external_assets: "[]".to_string(),
            reference_assets: "[]".to_string(),
            mcp_references: String::new(),
        };
    let prompt_overrides =
        crate::services::chapters::generation::prompt::ChapterGenerationPromptOverrides {
            creative_mode: Some("hook".to_string()),
            quality_notes: Some("压缩说明".to_string()),
            ..crate::services::chapters::generation::prompt::ChapterGenerationPromptOverrides::default()
        };

    let owner = BatchGenerationAttemptInputPlan::from_sources(
        provider_payload.clone(),
        prompt_overrides.clone(),
    );

    assert_eq!(owner.provider_payload, provider_payload);
    assert_eq!(owner.prompt_overrides, prompt_overrides);
}

#[test]
fn should_keep_prepared_batch_generation_step_execution_owner_contract() {
    let task_model = batch_generation_task::Model {
        id: "task-16".to_string(),
        project_id: "project-16".to_string(),
        user_id: "user-16".to_string(),
        start_chapter_number: 1,
        chapter_count: 3,
        chapter_ids: serde_json::json!(["chapter-16", "chapter-17", "chapter-18"]),
        style_id: None,
        target_word_count: 2200,
        enable_analysis: true,
        status: "running".to_string(),
        total_chapters: 3,
        completed_chapters: 1,
        failed_chapters: serde_json::json!([]),
        current_chapter_id: Some("chapter-16".to_string()),
        current_chapter_number: Some(16),
        current_retry_count: 2,
        max_retries: 6,
        created_at: Some(chrono::Utc::now().naive_utc()),
        started_at: Some(chrono::Utc::now().naive_utc()),
        completed_at: None,
        error_message: None,
    };
    let chapter_model = chapter::Model {
        id: "chapter-16".to_string(),
        project_id: "project-16".to_string(),
        chapter_number: 16,
        title: "第十六章".to_string(),
        content: Some("正文".to_string()),
        summary: None,
        word_count: 1900,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };

    let owner =
        PreparedBatchGenerationStepExecution::from_task_and_chapter(&task_model, &chapter_model);

    assert_eq!(owner.chapter_model.id, "chapter-16");
    assert_eq!(owner.chapter_model.project_id, "project-16");
    assert_eq!(owner.retry_count, 2);
    assert_eq!(owner.max_retries, 6);
}

#[test]
fn should_keep_batch_generation_follow_up_analysis_plan_owner_contract() {
    let generated_result = GeneratedChapterResult {
        chapter_id: "chapter-19".to_string(),
        chapter_number: 19,
        title: "第十九章".to_string(),
        content: "正文".to_string(),
        word_count: 2600,
        ..Default::default()
    };

    let owner = BatchGenerationFollowUpAnalysisPlan::from_generated_result(&generated_result);

    assert_eq!(owner.generated_result, generated_result);
}

#[test]
fn should_keep_batch_generation_post_analysis_terminal_plan_owner_contract() {
    let chapter_model = chapter::Model {
        id: "chapter-20-t".to_string(),
        project_id: "project-20".to_string(),
        chapter_number: 20,
        title: "第二十章".to_string(),
        content: Some("正文".to_string()),
        summary: None,
        word_count: 2800,
        status: "completed".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let progress = BatchGenerationStepProgress::new(6, 12);
    let success_state = Some(json!({
        "quality_metrics_summary": {
            "overall_score": 8.8
        }
    }));

    let success_owner = BatchGenerationPostAnalysisTerminalPlan::on_success(
        &chapter_model,
        &progress,
        success_state.clone(),
    );
    assert_eq!(success_owner.chapter_model.id, "chapter-20-t");
    assert_eq!(success_owner.progress, progress);
    assert_eq!(
        success_owner.outcome,
        BatchGenerationPostAnalysisTerminalOutcome::Success {
            current_quality_runtime_state: success_state
        }
    );

    let failure_owner = BatchGenerationPostAnalysisTerminalPlan::on_failure(
        &chapter_model,
        &progress,
        "章节分析失败".to_string(),
        analysis_key(None, 2),
    );
    assert_eq!(failure_owner.chapter_model.id, "chapter-20-t");
    assert_eq!(failure_owner.progress, progress);
    assert_eq!(
        failure_owner.outcome,
        BatchGenerationPostAnalysisTerminalOutcome::Failure {
            analysis_error: "章节分析失败".to_string(),
            key: analysis_key(None, 2)
        }
    );
}

#[tokio::test]
async fn should_build_batch_generation_retry_progression_plan_owner_contract() {
    let db = crate::services::chapters::test_support::task_db().await;
    let task = seed_cancel_runtime_owner_fixture(&db, "backoff-completed", "user-1").await;
    let mut active: batch_generation_task::ActiveModel = task.into();
    active.current_retry_count = Set(1);
    let previous = active.update(&db).await.unwrap();
    let mut active: batch_generation_task::ActiveModel = previous.clone().into();
    active.current_retry_count = Set(2);
    active.update(&db).await.unwrap();
    let started = tokio::time::Instant::now();
    let outcome = BatchGenerationRetryProgressionPlan::new(2)
        .execute(&db, &attempt_for_task(&previous))
        .await;
    assert!(started.elapsed() >= std::time::Duration::from_secs(4));

    assert_eq!(outcome, BatchGenerationAttemptProgression::Retry(2));
}

#[test]
fn should_build_batch_generation_post_write_guard_plan_owner_contract() {
    let owner = BatchGenerationPostWriteGuardPlan::for_chapter("chapter-22");

    assert_eq!(owner.chapter_id, "chapter-22");
    assert_eq!(
        BatchGenerationPostWriteGuardPlan::resolve(true, true),
        BatchGenerationPostWriteGuardOutcome::Continue
    );
    assert_eq!(
        BatchGenerationPostWriteGuardPlan::resolve(false, true),
        BatchGenerationPostWriteGuardOutcome::Stop
    );
    assert_eq!(
        BatchGenerationPostWriteGuardPlan::resolve(true, false),
        BatchGenerationPostWriteGuardOutcome::Stop
    );
}

#[test]
fn should_keep_retry_input_owner_on_resolved_compat_options_contract() {
    let compat = SingleChapterGenerationCompatOptions {
        web_research_enabled: true,
        web_research_query: Some("晚清码头夜航税卡".to_string()),
        story_creation_brief: Some("重试时应沿用运行态修复输入".to_string()),
        quality_notes: Some("压缩说明".to_string()),
        story_repair_summary: Some("减少解释段".to_string()),
        story_repair_targets: vec!["提前冲突".to_string()],
        ..SingleChapterGenerationCompatOptions::default()
    };

    assert!(compat.web_research_enabled());
    assert_eq!(compat.web_research_query(), Some("晚清码头夜航税卡"));
    assert_eq!(compat.story_creation_brief(), "重试时应沿用运行态修复输入");
    assert_eq!(compat.quality_notes(), "压缩说明");
    assert_eq!(compat.story_repair_summary(), "减少解释段");
    assert_eq!(compat.story_repair_targets(), &["提前冲突".to_string()]);
}

#[test]
fn should_build_retry_current_chapter_attempt_progression_contract() {
    let outcome = BatchGenerationAttemptProgression::Retry(2);

    assert_eq!(outcome, BatchGenerationAttemptProgression::Retry(2));
}

#[test]
fn should_continue_post_write_guard_only_when_task_exists_and_chapter_content_written() {
    assert_eq!(
        super::BatchGenerationPostWriteGuardPlan::resolve(true, true),
        super::BatchGenerationPostWriteGuardOutcome::Continue
    );
    assert_eq!(
        super::BatchGenerationPostWriteGuardPlan::resolve(false, true),
        super::BatchGenerationPostWriteGuardOutcome::Stop
    );
    assert_eq!(
        super::BatchGenerationPostWriteGuardPlan::resolve(true, false),
        super::BatchGenerationPostWriteGuardOutcome::Stop
    );
    assert_eq!(
        super::BatchGenerationPostWriteGuardPlan::resolve(false, false),
        super::BatchGenerationPostWriteGuardOutcome::Stop
    );
}

#[tokio::test]
async fn should_fail_post_write_guard_when_generated_chapter_content_is_empty() {
    let db = Database::connect("sqlite::memory:")
        .await
        .expect("connect sqlite memory db");
    let builder = db.get_database_backend();
    let schema = Schema::new(builder);
    db.execute(builder.build(&schema.create_table_from_entity(batch_generation_task::Entity)))
        .await
        .expect("create batch_generation_task table");
    db.execute(builder.build(&schema.create_table_from_entity(chapter::Entity)))
        .await
        .expect("create chapter table");

    let now = chrono::Utc::now().naive_utc();
    batch_generation_task::ActiveModel {
        id: Set("batch-empty-content-guard".to_string()),
        project_id: Set("project-empty-content-guard".to_string()),
        user_id: Set("user-empty-content-guard".to_string()),
        start_chapter_number: Set(2),
        chapter_count: Set(2),
        chapter_ids: Set(json!([
            "chapter-empty-content-2",
            "chapter-empty-content-3"
        ])),
        style_id: Set(None),
        target_word_count: Set(2800),
        enable_analysis: Set(true),
        status: Set("running".to_string()),
        total_chapters: Set(2),
        completed_chapters: Set(0),
        failed_chapters: Set(json!([])),
        current_chapter_id: Set(Some("chapter-empty-content-2".to_string())),
        current_chapter_number: Set(Some(2)),
        current_retry_count: Set(0),
        max_retries: Set(3),
        created_at: Set(Some(now)),
        started_at: Set(Some(now)),
        completed_at: Set(None),
        error_message: Set(None),
    }
    .insert(&db)
    .await
    .expect("insert batch task");

    chapter::ActiveModel {
        id: Set("chapter-empty-content-2".to_string()),
        project_id: Set("project-empty-content-guard".to_string()),
        chapter_number: Set(2),
        title: Set("第二章".to_string()),
        content: Set(Some("   ".to_string())),
        summary: Set(None),
        word_count: Set(0),
        status: Set("draft".to_string()),
        outline_id: Set(None),
        sub_index: Set(0),
        expansion_plan: Set(None),
        created_at: Set(now),
        updated_at: Set(None),
    }
    .insert(&db)
    .await
    .expect("insert empty chapter");

    let error = super::BatchGenerationPostWriteGuardPlan::for_chapter("chapter-empty-content-2")
        .execute(&db, "batch-empty-content-guard")
        .await
        .expect_err("empty generated content should route to retry failure");

    assert_eq!(error, "章节生成完成后正文未写入");
}

#[test]
fn should_not_project_manual_review_generated_result_into_quality_gate_runtime_state() {
    let runtime_state =
        super::build_non_applied_generated_result_quality_runtime_state(&GeneratedChapterResult {
            chapter_id: "chapter-manual-review".to_string(),
            chapter_number: 2,
            title: "第二章".to_string(),
            content: "候选正文".to_string(),
            word_count: 1200,
            content_applied: false,
            provisional_draft_saved: false,
            quality_gate_action: Some("manual_review".to_string()),
            quality_gate_message: Some("建议继续修复".to_string()),
            quality_metrics: Some(json!({
                "quality_gate": {
                    "decision": "manual_review",
                    "label": "建议继续修复",
                    "summary": "质量不足"
                }
            })),
            candidate_draft: Some(json!({
                "repair_payload": {
                    "quality_gate_decision": "manual_review",
                    "quality_gate_label": "建议继续修复",
                    "phase": "quality_blocked"
                }
            })),
            ..Default::default()
        });

    assert!(runtime_state.get("active_story_repair_payload").is_none());
    assert_eq!(
        runtime_state["latest_quality_metrics"]["quality_gate"]["decision"],
        "manual_review"
    );
}

#[test]
fn should_route_generic_step_error_to_retry_owner_when_budget_allows() {
    let chapter_model = chapter::Model {
        id: "chapter-10".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 10,
        title: "长夜".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 1800,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let plan = super::BatchGenerationGenericFailureRoutingPlan::from_step_error(
        &chapter_model,
        &BatchGenerationStepProgress::new(2, 6),
        1,
        3,
        BatchGenerationFailureKind::GenerationError,
        "provider timeout",
    );

    assert!(matches!(
        plan,
        super::BatchGenerationGenericFailureRoutingPlan::Retry(
            super::BatchGenerationRetryPersistencePlan {
                next_retry_count,
                max_retries,
                error_message,
                ..
            }
        ) if next_retry_count == 2 && max_retries == 3 && error_message == "provider timeout"
    ));
}

#[test]
fn should_route_generic_step_error_to_failed_owner_when_retry_budget_exhausted() {
    let chapter_model = chapter::Model {
        id: "chapter-11".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 11,
        title: "回潮".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 1900,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let plan = super::BatchGenerationGenericFailureRoutingPlan::from_step_error(
        &chapter_model,
        &BatchGenerationStepProgress::new(4, 6),
        3,
        3,
        BatchGenerationFailureKind::GenerationError,
        "provider timeout",
    );

    assert!(matches!(
        plan,
        super::BatchGenerationGenericFailureRoutingPlan::Stop(
            super::BatchGenerationRuntimePersistencePlan {
                completed_chapters,
                total_chapters,
                current_retry_count,
                error_message,
                failed_chapter_entry,
                ..
            }
        ) if completed_chapters == 4
            && total_chapters == 6
            && current_retry_count == Some(3)
            && error_message.as_deref() == Some("第11章生成失败(重试3次): provider timeout")
            && failed_chapter_entry
                .as_ref()
                .and_then(|entry| entry.get("retry_count"))
                == Some(&json!(3))
            && failed_chapter_entry
                .as_ref()
                .and_then(|entry| entry.get("error"))
                == Some(&json!("provider timeout"))
    ));
}

#[test]
fn should_route_project_mismatch_step_error_to_failed_owner_without_chapter_number() {
    let plan = super::BatchGenerationGenericFailureRoutingPlan::from_step_context(
        super::BatchGenerationStepFailureContext::new(
            "chapter-12",
            None,
            None,
            &BatchGenerationStepProgress::new(1, 6),
            3,
            "章节 chapter-12 项目不匹配",
        ),
        3,
        BatchGenerationFailureKind::GenerationError,
    );

    assert!(matches!(
        plan,
        super::BatchGenerationGenericFailureRoutingPlan::Stop(
            super::BatchGenerationRuntimePersistencePlan {
                completed_chapters,
                total_chapters,
                current_retry_count,
                error_message,
                failed_chapter_entry,
                ..
            }
        ) if completed_chapters == 1
            && total_chapters == 6
            && current_retry_count == Some(3)
            && error_message.as_deref()
                == Some("章节生成失败(重试3次): 章节 chapter-12 项目不匹配")
            && failed_chapter_entry
                .as_ref()
                .and_then(|entry| entry.get("error"))
                == Some(&json!("章节 chapter-12 项目不匹配"))
            && failed_chapter_entry
                .as_ref()
                .and_then(|entry| entry.get("retry_count"))
                == Some(&json!(3))
    ));
}

#[test]
fn should_route_prerequisite_block_message_to_failed_owner() {
    let chapter_model = chapter::Model {
        id: "chapter-13".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 13,
        title: "断桥".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 2000,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let plan = super::BatchGenerationGenericFailureRoutingPlan::from_step_error(
        &chapter_model,
        &BatchGenerationStepProgress::new(2, 6),
        3,
        3,
        BatchGenerationFailureKind::GenerationError,
        "章节生成失败: 前置章节尚未完成: 2, 3 章",
    );

    assert!(matches!(
        plan,
        super::BatchGenerationGenericFailureRoutingPlan::Stop(
            super::BatchGenerationRuntimePersistencePlan {
                error_message,
                failed_chapter_entry,
                ..
            }
        ) if error_message.as_deref()
            == Some("第13章生成失败(重试3次): 章节生成失败: 前置章节尚未完成: 2, 3 章")
            && failed_chapter_entry
                .as_ref()
                .and_then(|entry| entry.get("error"))
                == Some(&json!("章节生成失败: 前置章节尚未完成: 2, 3 章"))
    ));
}

#[test]
fn should_build_failed_chapter_entry_with_runtime_owner_fields() {
    let entry = super::build_batch_generation_failed_chapter_entry(
        Some("chapter-7"),
        Some(7),
        Some("高潮前夜"),
        "生成失败：模型超时",
        2,
    );

    assert_eq!(entry["chapter_id"], "chapter-7");
    assert_eq!(entry["chapter_number"], 7);
    assert_eq!(entry["title"], "高潮前夜");
    assert_eq!(entry["error"], "生成失败：模型超时");
    assert_eq!(entry["retry_count"], 2);
}

#[test]
fn should_build_failed_persistence_plan_with_split_entry_and_task_errors() {
    let plan = super::BatchGenerationRuntimePersistencePlan::failed(
        super::BatchGenerationFailedChapterContext::new(
            Some("chapter-7"),
            Some(7),
            Some("高潮前夜"),
            super::BatchGenerationStepProgress::new(2, 5),
            3,
        ),
        BatchGenerationFailureKind::GenerationError,
        "provider timeout".to_string(),
        "第7章生成失败(重试3次): provider timeout".to_string(),
    );

    assert_eq!(plan.current_retry_count, Some(3));
    assert_eq!(
        plan.error_message.as_deref(),
        Some("第7章生成失败(重试3次): provider timeout")
    );
    assert_eq!(
        plan.failed_chapter_entry
            .as_ref()
            .and_then(|entry| entry.get("error")),
        Some(&json!("provider timeout"))
    );
    assert_eq!(
        plan.failed_chapter_entry
            .as_ref()
            .and_then(|entry| entry.get("retry_count")),
        Some(&json!(3))
    );
}

#[test]
fn should_build_generic_failed_task_error_message_without_chapter_number() {
    assert_eq!(
        super::build_batch_generation_failed_task_error_message(
            None,
            3,
            "章节 chapter-missing 不存在"
        ),
        "章节生成失败(重试3次): 章节 chapter-missing 不存在"
    );
}

#[test]
fn should_build_quality_gate_blocked_failed_chapter_entry_with_terminal_semantics() {
    let entry = super::build_quality_gate_blocked_failed_chapter_entry(
        Some("chapter-7"),
        Some(7),
        Some("高潮前夜"),
        "第7章质量门禁未通过，建议继续修复: 自动修复预算已耗尽",
        3,
        &BatchGenerationFailedTerminalSemantics {
            kind: BatchGenerationFailedTerminalKind::ManualReview,
            reason: "manual_review",
            label: "自动修复预算已耗尽".to_string(),
            review_required: true,
            can_resume: false,
        },
        Some(&json!({
            "active_story_repair_payload": {
                "quality_gate_failed_metrics": ["节奏", "信息密度"]
            }
        })),
    );

    assert_eq!(entry["chapter_id"], "chapter-7");
    assert_eq!(entry["retry_count"], 3);
    assert_eq!(entry["quality_gate_decision"], "manual_review");
    assert_eq!(entry["quality_gate_label"], "自动修复预算已耗尽");
    assert_eq!(entry["quality_gate_status"], "failed");
    assert_eq!(
        entry["quality_gate_failed_metrics"],
        json!(["节奏", "信息密度"])
    );
    assert_eq!(entry["phase"], "quality_blocked");
    assert!(entry.get("terminal_reason").is_none());
    assert!(entry.get("terminal_label").is_none());
    assert!(entry.get("review_required").is_none());
    assert!(entry.get("can_resume").is_none());
}

#[test]
fn should_build_quality_gate_blocked_persistence_plan_from_terminal_semantics_owner() {
    let persistence_plan =
        super::BatchGenerationRuntimePersistencePlan::failed_quality_gate_blocked(
            super::BatchGenerationFailedChapterContext::new(
                Some("chapter-7"),
                Some(7),
                Some("高潮前夜"),
                super::BatchGenerationStepProgress::new(2, 5),
                3,
            ),
            &BatchGenerationFailedTerminalSemantics {
                kind: BatchGenerationFailedTerminalKind::ManualReview,
                reason: "manual_review",
                label: "自动修复预算已耗尽".to_string(),
                review_required: true,
                can_resume: false,
            },
            Some(&json!({
                "quality_metrics_summary": {
                    "quality_gate": {
                        "failed_metrics": [{"label": "节奏"}]
                    }
                }
            })),
            "第7章质量门禁未通过，建议继续修复: 自动修复预算已耗尽".to_string(),
        );

    assert_eq!(
        persistence_plan.current_chapter_id.as_deref(),
        Some("chapter-7")
    );
    assert_eq!(persistence_plan.current_chapter_number, Some(7));
    assert_eq!(persistence_plan.completed_chapters, 2);
    assert_eq!(persistence_plan.total_chapters, 5);
    assert_eq!(
        persistence_plan.error_message.as_deref(),
        Some("第7章质量门禁未通过，建议继续修复: 自动修复预算已耗尽")
    );
    assert_eq!(persistence_plan.current_retry_count, Some(3));
    assert_eq!(
        persistence_plan
            .failed_chapter_entry
            .as_ref()
            .and_then(|entry| entry.get("quality_gate_label")),
        Some(&json!("自动修复预算已耗尽"))
    );
    assert_eq!(
        persistence_plan
            .failed_chapter_entry
            .as_ref()
            .and_then(|entry| entry.get("quality_gate_status")),
        Some(&json!("failed"))
    );
    assert_eq!(
        persistence_plan
            .failed_chapter_entry
            .as_ref()
            .and_then(|entry| entry.get("quality_gate_failed_metrics")),
        Some(&json!(["节奏"]))
    );
    assert!(persistence_plan
        .failed_chapter_entry
        .as_ref()
        .and_then(|entry| entry.get("terminal_reason"))
        .is_none());
}

#[test]
fn should_extract_quality_gate_failed_metrics_from_runtime_state_sources() {
    let from_active_payload =
        super::extract_quality_gate_failed_metrics_from_runtime_state(Some(&json!({
            "active_story_repair_payload": {
                "quality_gate_failed_metrics": ["节奏", "信息密度", "节奏"]
            }
        })));
    assert_eq!(from_active_payload, vec!["节奏", "信息密度"]);

    let from_quality_gate =
        super::extract_quality_gate_failed_metrics_from_runtime_state(Some(&json!({
            "quality_metrics_summary": {
                "quality_gate": {
                    "failed_metrics": [{"label": "人物"}, {"label": "节奏"}]
                }
            }
        })));
    assert_eq!(from_quality_gate, vec!["人物", "节奏"]);
}

#[test]
fn should_apply_shared_manual_review_terminal_fields_and_quality_gate() {
    let mut payload = serde_json::Map::new();
    super::apply_manual_review_terminal_fields(&mut payload, "建议继续修复");
    assert_eq!(payload["quality_gate_decision"], "manual_review");
    assert_eq!(payload["quality_gate_label"], "建议继续修复");
    assert_eq!(payload["phase"], "quality_blocked");

    let mut gate = json!({});
    crate::services::chapters::generation::runtime::quality_runtime_context_owner::normalize_terminal_quality_gate_payload(
        &mut gate,
        "建议继续修复",
    );
    assert_eq!(gate["quality_gate"]["status"], "failed");
    assert_eq!(gate["quality_gate"]["decision"], "manual_review");
    assert_eq!(gate["quality_gate"]["label"], "建议继续修复");
}

#[test]
fn should_apply_shared_terminal_normalization_to_history_and_context() {
    let mut history = json!([
        {
            "overall_score": 81,
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        }
    ]);
    shared_normalize_terminal_quality_history(&mut history, "建议继续修复");
    assert_eq!(history[0]["quality_gate"]["status"], "failed");
    assert_eq!(history[0]["quality_gate"]["decision"], "manual_review");
    assert_eq!(history[0]["quality_gate"]["label"], "建议继续修复");

    let mut context = json!({
        "recent_metrics": [{
            "overall_score": 81,
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        }],
        "quality_gate_counts": {
            "auto_repair": 1
        },
        "recent_manual_review_count": 0,
        "recent_auto_repair_count": 1
    });
    shared_normalize_terminal_quality_history_context(&mut context, "建议继续修复");
    assert_eq!(
        context["recent_metrics"][0]["quality_gate"]["status"],
        "failed"
    );
    assert_eq!(
        context["recent_metrics"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        context["recent_metrics"][0]["quality_gate"]["label"],
        "建议继续修复"
    );
    assert_eq!(context["quality_gate_counts"]["manual_review"], 1);
    assert!(context["quality_gate_counts"].get("auto_repair").is_none());
    assert_eq!(context["recent_manual_review_count"], 1);
    assert_eq!(context["recent_auto_repair_count"], 0);
}

#[test]
fn should_apply_shared_terminal_runtime_patch_sections() {
    let runtime_state = json!({
        "quality_metrics_summary": {
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        },
        "latest_quality_metrics": {
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        },
        "quality_metrics_history": [{
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        }],
        "quality_metrics_summary_state": {
            "recent_history": [{
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                }
            }]
        },
        "quality_history_context": {
            "recent_metrics": [{
                "quality_gate": {
                    "status": "warning",
                    "decision": "auto_repair",
                    "label": "建议继续修复"
                }
            }],
            "quality_gate_counts": {"auto_repair": 1},
            "recent_manual_review_count": 0,
            "recent_auto_repair_count": 1
        }
    });

    let mut payload = serde_json::Map::new();
    apply_terminal_quality_runtime_patch_contract(
        &mut payload,
        Some(&runtime_state),
        runtime_state.get("active_story_repair_payload"),
        "建议继续修复",
    );

    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["latest_quality_metrics"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["quality_metrics_history"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["quality_metrics_summary_state"]["recent_history"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["quality_history_context"]["recent_metrics"][0]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["quality_history_context"]["quality_gate_counts"]["manual_review"],
        1
    );
}

#[test]
fn should_build_and_apply_shared_manual_review_terminal_runtime_patch_contract() {
    let runtime_state = json!({
        "quality_metrics_summary": {
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            }
        },
        "active_story_repair_payload": {
            "quality_gate_decision": "auto_repair",
            "quality_gate_label": "建议继续修复",
            "phase": "repair_pending"
        }
    });

    let mut payload = build_manual_review_terminal_runtime_patch_contract(7, "建议继续修复");
    apply_terminal_quality_runtime_patch_contract(
        &mut payload,
        Some(&runtime_state),
        runtime_state.get("active_story_repair_payload"),
        "建议继续修复",
    );

    assert_eq!(
        payload["analysis_task_message"],
        "第 7 章质量门禁未通过，建议继续修复"
    );
    assert_eq!(payload["analysis_task_progress"], 100);
    assert!(payload["analysis_last_error"].is_null());
    assert_eq!(payload["quality_gate_decision"], "manual_review");
    assert_eq!(payload["quality_gate_label"], "建议继续修复");
    assert_eq!(payload["phase"], "quality_blocked");
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate"]["decision"],
        "manual_review"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["quality_gate_decision"],
        "manual_review"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["quality_gate_label"],
        "建议继续修复"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["phase"],
        "quality_blocked"
    );
}

#[test]
fn should_build_shared_retry_quality_runtime_patch_contract() {
    let runtime_state = json!({
        "active_story_repair_payload": {
            "summary": "继续补强冲突",
            "quality_gate_decision": "manual_review",
            "quality_gate_label": "建议继续修复",
            "phase": "quality_blocked"
        }
    });
    let payload = build_retry_quality_runtime_patch_contract_from_workflow_state(
        Some(&runtime_state),
        7,
        "自动修复后重试",
    );

    assert_eq!(
        payload["analysis_task_message"],
        "第 7 章触发质量修复，等待重试"
    );
    assert_eq!(payload["analysis_task_progress"], 100);
    assert!(payload["analysis_last_error"].is_null());
    assert_eq!(payload["quality_gate_decision"], "auto_repair");
    assert_eq!(payload["quality_gate_label"], "自动修复后重试");
    assert_eq!(payload["phase"], "repair_pending");
    assert_eq!(
        payload["active_story_repair_payload"]["quality_gate_decision"],
        "auto_repair"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["quality_gate_label"],
        "自动修复后重试"
    );
    assert_eq!(
        payload["active_story_repair_payload"]["phase"],
        "repair_pending"
    );
}

#[test]
fn should_build_shared_retry_quality_runtime_patch_from_summary_only_quality_context() {
    let runtime_state = json!({
        "batch_request_runtime_state": {
            "compat_options": {}
        },
        "quality_metrics_summary": {
            "overall_score": 84,
            "repair_guidance": {
                "summary": "当前章节需要压缩说明"
            },
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "建议继续修复"
            },
            "quality_runtime_context": {
                "scope": "batch",
                "recent_metrics": [
                    {
                        "overall_score": 84,
                        "quality_gate": {
                            "status": "warning",
                            "decision": "auto_repair",
                            "label": "建议继续修复"
                        }
                    },
                    {
                        "overall_score": 88,
                        "repair_guidance": {
                            "summary": "上一章总体稳定"
                        },
                        "quality_gate": {
                            "status": "passed",
                            "decision": "continue",
                            "label": "通过"
                        }
                    }
                ]
            }
        },
        "active_story_repair_payload": {
            "summary": "继续补强冲突",
            "scope": "batch",
            "quality_gate_decision": "manual_review",
            "quality_gate_label": "建议继续修复",
            "phase": "quality_blocked"
        }
    });

    let payload = build_retry_quality_runtime_patch_contract_from_workflow_state(
        Some(&runtime_state),
        7,
        "自动修复后重试",
    );

    assert_eq!(payload["quality_gate_decision"], "auto_repair");
    assert_eq!(
        payload["quality_metrics_summary"]["quality_gate"]["decision"],
        "auto_repair"
    );
    assert_eq!(payload["latest_quality_metrics"]["overall_score"], 84);
    assert_eq!(payload["quality_metrics_history"][0]["overall_score"], 88);
    assert_eq!(payload["quality_metrics_history"][1]["overall_score"], 84);
    assert_eq!(
        payload["quality_metrics_history"][1]["quality_gate"]["decision"],
        "auto_repair"
    );
    assert_eq!(payload["quality_metrics_summary_state"]["scope"], "batch");
    assert_eq!(payload["quality_metrics_summary_state"]["chapter_count"], 2);
    assert_eq!(payload["quality_history_context"]["scope"], "batch");
    assert_eq!(
        payload["quality_history_context"]["quality_gate_counts"]["auto_repair"],
        2
    );
    assert!(payload["quality_history_context"]["quality_gate_counts"]
        .get("manual_review")
        .is_none());
    assert_eq!(
        payload["active_story_repair_payload"]["quality_gate_decision"],
        "auto_repair"
    );
}

#[test]
fn should_not_resolve_manual_review_terminal_semantics_from_current_quality_runtime_state() {
    let current_quality_runtime_state = json!({
        "quality_metrics_summary": {
            "quality_gate": {
                "status": "failed",
                "decision": "manual_review",
                "label": "建议继续修复"
            }
        },
        "latest_quality_metrics": {
            "quality_gate": {
                "status": "failed",
                "decision": "manual_review",
                "label": "建议继续修复"
            }
        },
        "active_story_repair_payload": {
            "summary": "继续补强冲突",
            "quality_gate_decision": "manual_review",
            "quality_gate_label": "建议继续修复",
            "phase": "quality_blocked"
        }
    });

    let semantics = super::resolve_batch_generation_quality_gate_terminal_semantics(
        None,
        Some(&current_quality_runtime_state),
        3,
        3,
    )
    .expect("fallback terminal semantics");

    assert_eq!(semantics.kind, BatchGenerationFailedTerminalKind::Error);
    assert_eq!(semantics.reason, "error");
    assert_eq!(semantics.label, "执行失败");
    assert!(!semantics.review_required);
    assert!(semantics.can_resume);
}

#[test]
fn should_resolve_retry_terminal_semantics_from_current_quality_runtime_state() {
    let current_quality_runtime_state = json!({
        "quality_metrics_summary": {
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "自动修复后重试"
            }
        },
        "latest_quality_metrics": {
            "quality_gate": {
                "status": "warning",
                "decision": "auto_repair",
                "label": "自动修复后重试"
            }
        },
        "active_story_repair_payload": {
            "summary": "继续补强冲突",
            "quality_gate_decision": "auto_repair",
            "quality_gate_label": "自动修复后重试",
            "phase": "repair_pending"
        }
    });

    let semantics = super::resolve_batch_generation_quality_gate_terminal_semantics(
        None,
        Some(&current_quality_runtime_state),
        0,
        3,
    )
    .expect("retry terminal semantics");

    assert_eq!(semantics.kind, BatchGenerationFailedTerminalKind::Retry);
    assert_eq!(semantics.reason, "retry");
    assert_eq!(semantics.label, "自动修复后重试");
    assert!(!semantics.review_required);
    assert!(semantics.can_resume);
}

#[test]
fn should_not_route_quality_gate_manual_review_to_stop_owner() {
    let chapter_model = chapter::Model {
        id: "chapter-12".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 12,
        title: "潮声".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 2100,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let plan = super::BatchGenerationQualityGateRoutingPlan::from_terminal_semantics(
        &chapter_model,
        &BatchGenerationStepProgress::new(3, 7),
        Some(&json!({
            "active_story_repair_payload": {
                "quality_gate_decision": "manual_review",
                "quality_gate_label": "建议继续修复",
                "phase": "quality_blocked"
            }
        })),
        3,
        3,
        BatchGenerationFailedTerminalSemantics {
            kind: BatchGenerationFailedTerminalKind::ManualReview,
            reason: "manual_review",
            label: "建议继续修复".to_string(),
            review_required: true,
            can_resume: false,
        },
    );
    assert_eq!(plan, None);
}

#[test]
fn should_route_quality_gate_auto_repair_to_retry_owner() {
    let chapter_model = chapter::Model {
        id: "chapter-13".to_string(),
        project_id: "project-1".to_string(),
        chapter_number: 13,
        title: "回港".to_string(),
        content: Some("content".to_string()),
        summary: None,
        word_count: 2200,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: chrono::Utc::now().naive_utc(),
        updated_at: None,
    };
    let plan = super::BatchGenerationQualityGateRoutingPlan::from_terminal_semantics(
        &chapter_model,
        &BatchGenerationStepProgress::new(1, 7),
        Some(&json!({
            "active_story_repair_payload": {
                "quality_gate_decision": "auto_repair",
                "quality_gate_label": "自动修复后重试",
                "phase": "repair_pending"
            }
        })),
        1,
        3,
        BatchGenerationFailedTerminalSemantics {
            kind: BatchGenerationFailedTerminalKind::Retry,
            reason: "retry",
            label: "自动修复后重试".to_string(),
            review_required: false,
            can_resume: true,
        },
    )
    .expect("retry routing plan");

    assert!(matches!(
        plan,
        super::BatchGenerationQualityGateRoutingPlan::Retry {
            runtime_state_patch,
            next_retry_count,
            persistence_plan:
                super::BatchGenerationRetryPersistencePlan {
                    error_message,
                    ..
                },
        } if runtime_state_patch["quality_gate_decision"] == "auto_repair"
            && next_retry_count == 2
            && error_message == "第13章触发质量修复重试: 自动修复后重试"
    ));
}

#[test]
fn should_append_failed_chapter_entry_without_losing_existing_items() {
    let merged = super::append_failed_chapter_entry(
        &json!([{"chapter_id": "chapter-1"}]),
        Some(&json!({
            "chapter_id": "chapter-2",
            "error": "boom"
        })),
    );

    assert_eq!(
        merged,
        json!([
            {"chapter_id": "chapter-1"},
            {"chapter_id": "chapter-2", "error": "boom"}
        ])
    );
}

#[tokio::test]
async fn should_skip_batch_generation_follow_up_analysis_when_disabled() {
    let (session, _) =
        BatchGenerationRuntimeSession::from_execution_input(BatchGenerationExecutionInput {
            user_id: "user-10".to_string(),
            chapter_ids: vec!["chapter-3".to_string()],
            target_word_count: 2800,
            compat_options: SingleChapterGenerationCompatOptions {
                enable_analysis: false,
                ..Default::default()
            },
            ai_config: AIConfig::default(),
            role_policy_context: None,
            candidate_gateway_config: test_candidate_gateway_config(),
        });

    let outcome =
        BatchGenerationFollowUpAnalysisPlan::from_generated_result(&GeneratedChapterResult {
            chapter_id: "chapter-3".to_string(),
            chapter_number: 3,
            title: "第三章".to_string(),
            content: "正文".to_string(),
            word_count: 2,
            ..Default::default()
        })
        .execute(
            &sea_orm::DatabaseConnection::Disconnected,
            &attempt_for_task(&build_task("running")),
            &session,
        )
        .await;
    assert!(matches!(outcome, Ok(None)));
}

#[tokio::test]
async fn batch_resume_missing_commit_at_chapter_start_reports_conflict() {
    use crate::models::generation_history;
    use crate::services::chapters::batch_generation::resume_task_command::{
        resume_launch_owner::ResumeExecutionDispatchPlan,
        resume_task_command_owner::prepare_owned_batch_generation_resume,
    };
    let db = crate::services::chapters::test_support::task_db().await;
    let (task, _, chapter, _) = seed_analysis_result(&db, 0).await;
    let task = seed_analysis_resume(&db, task).await;
    let mut active: batch_generation_task::ActiveModel = task.clone().into();
    active.status = Set("failed".into());
    active.update(&db).await.unwrap();
    let history = generation_history::Entity::find().all(&db).await.unwrap();
    let launch = prepare_owned_batch_generation_resume(
        &db,
        &task.id,
        &task.user_id,
        test_candidate_gateway_config(),
    )
    .await
    .unwrap();
    let ResumeExecutionDispatchPlan::Batch { runtime_input } = launch.dispatch_plan() else {
        panic!("expected batch resume");
    };
    let queued = launch
        .reset_persistence_plan()
        .clone()
        .persist(&db)
        .await
        .unwrap();

    // 领取成功后、构造模型输入前模拟凭据丢失。
    db.execute_unprepared(
        "CREATE TRIGGER lose_commit AFTER UPDATE ON batch_generation_snapshots
         WHEN json_extract(NEW.workflow_runtime_state, '$.last_event') = 'chapter_start'
          AND json_type(NEW.workflow_runtime_state, '$.batch_chapter_commit_v1') = 'object'
         BEGIN UPDATE batch_generation_snapshots
           SET workflow_runtime_state = json_remove(NEW.workflow_runtime_state, '$.batch_chapter_commit_v1')
           WHERE batch_task_id = NEW.batch_task_id;
         END"
    ).await.unwrap();
    BatchGenerationRuntimeLifecyclePlan::start(&db, &queued, *runtime_input.clone()).await;
    let saved = batch_generation_task::Entity::find_by_id(&task.id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(saved.status, "failed");
    assert!(saved
        .error_message
        .unwrap()
        .contains(super::chapter_commit::CHANGED));
    assert_eq!(saved.current_retry_count, 0);
    assert_eq!(saved.completed_chapters, 0);
    assert_eq!(
        generation_history::Entity::find().all(&db).await.unwrap(),
        history
    );
    assert_eq!(
        chapter::Entity::find_by_id(&chapter.id)
            .one(&db)
            .await
            .unwrap(),
        Some(chapter)
    );
}

#[tokio::test]
async fn batch_resume_never_regenerates_when_commit_changes_after_claim() {
    use super::chapter_commit::{CHANGED, KEY};
    let (db, task) = analysis_task_db().await;
    let mut chapter =
        crate::services::chapters::test_support::prerequisite_test_chapter(3, Some("正文"));
    chapter.id = task.current_chapter_id.clone().unwrap();
    let session = preparation_session(task.user_id.clone());
    let expected = json!({"chapter_id":chapter.id,"digest":crate::services::chapters::content_digest::chapter_content_digest("正文"),"applied":true});
    let mut replaced = expected.clone();
    replaced["applied"] = json!(false);
    for commit in [Value::Null, replaced, expected.clone()] {
        super::upsert_batch_generation_runtime_snapshot(&db, &task.id, json!({(KEY):commit}))
            .await
            .unwrap();
        let restored = BatchGenerationAttemptInputPlan::execute(
            &db,
            &attempt_for_task(&task),
            &session,
            &chapter,
            Some(&expected),
        )
        .await;
        if commit == expected {
            assert_eq!(restored.unwrap().content, "正文");
        } else {
            assert_eq!(restored.unwrap_err(), CHANGED);
        }
    }
}

#[tokio::test]
async fn batch_resume_preserves_validated_position_until_claim() {
    let db = crate::services::chapters::test_support::task_db().await;
    assert_resume_position_until_claim(&db).await;
}

async fn assert_resume_position_until_claim(db: &DatabaseConnection) {
    use super::{
        chapter_commit::KEY, BatchGenerationRuntimePersistencePlan as Plan, GenerationTaskWrite,
    };
    let mut task = build_task("failed");
    task.id = "resume-position".into();
    task.chapter_ids = json!(["previous", "chapter-1"]);
    task.chapter_count = 2;
    let id = task.id.as_str();
    batch_generation_task::ActiveModel::from(task.clone())
        .insert(db)
        .await
        .unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(db, id);
    let read_task = || batch_generation_task::Entity::find_by_id(id).one(db);
    let validated = json!({
        (KEY): {"chapter_id":"chapter-1","history_id":"original","task_id":id},
        "batch_last_completed_chapter_id":"previous"
    });
    let resume = |state| {
        GenerationTaskWrite::Resume {
            expected_status: "failed".into(),
            expected_completed_at: None,
        }
        .persist(
            db,
            id,
            batch_generation_task::ActiveModel {
                status: Set("pending".into()),
                ..Default::default()
            },
            state,
        )
    };
    super::upsert_batch_generation_runtime_snapshot(db, id, validated.clone())
        .await
        .unwrap();
    let original = snapshot().await.unwrap().unwrap();
    for patch in [
        json!({(KEY):null}),
        json!({(KEY):{"chapter_id":"chapter-1","history_id":"other","task_id":id}}),
        json!({"batch_last_completed_chapter_id":"chapter-1"}),
    ] {
        let stale = merge_batch_generation_runtime_state(Some(validated.clone()), patch);
        assert!(resume(stale).await.is_err());
        assert_eq!(read_task().await.unwrap().as_ref(), Some(&task));
        assert_eq!(snapshot().await.unwrap().as_ref(), Some(&original));
    }

    let queued = resume(validated).await.unwrap();
    let pending = read_task().await.unwrap().unwrap();
    let dispatched = snapshot().await.unwrap().unwrap();
    for patch in [
        json!({(KEY):null}),
        json!({(KEY):{"chapter_id":"chapter-1","history_id":"other","task_id":id}}),
        json!({"batch_last_completed_chapter_id":null}),
    ] {
        let mut row: batch_generation_snapshot::ActiveModel = dispatched.clone().into();
        row.workflow_runtime_state = Set(Some(merge_batch_generation_runtime_state(
            dispatched.workflow_runtime_state.clone(),
            patch,
        )));
        let damaged = row.update(db).await.unwrap();
        assert_eq!(
            queued.check_dispatch(damaged.workflow_runtime_state.as_ref()),
            Err("checkpoint_changed")
        );
        assert!(Plan::claim(db, &queued, &task.user_id, 1).await.is_err());
        assert_eq!(read_task().await.unwrap().as_ref(), Some(&pending));
        assert_eq!(snapshot().await.unwrap(), Some(damaged));
    }
    let mut row: batch_generation_snapshot::ActiveModel = dispatched.clone().into();
    row.workflow_runtime_state = Set(dispatched.workflow_runtime_state);
    row.update(db).await.unwrap();
    let _registration = Plan::claim(db, &queued, &task.user_id, 1).await.unwrap();
}

#[tokio::test]
async fn invalid_dispatch_marker_does_not_consume_the_pending_task() {
    use super::{
        BatchGenerationResumeResetPersistencePlan as Reset,
        BatchGenerationRuntimePersistencePlan as Plan, ResumeBatchGenerationCommandState,
    };
    use crate::services::chapters::batch_generation::read_context::recover_generation_task_if_needed;
    let db = crate::services::chapters::test_support::task_db().await;
    let mut task = build_task("pending");
    task.id = "damaged-dispatch".into();
    task.created_at = Some(chrono::Utc::now().naive_utc() - chrono::Duration::minutes(10));
    let id = task.id.as_str();
    let queued = super::GenerationTaskWrite::Create
        .persist(&db, id, task.clone().into(), json!({"phase":"pending"}))
        .await
        .unwrap();
    let snapshot = || super::load_chapter_generation_snapshot(&db, id);
    let original = snapshot().await.unwrap().unwrap();
    assert_eq!(
        queued.check_dispatch(original.workflow_runtime_state.as_ref()),
        Ok(())
    );
    assert_eq!(queued.check_dispatch(None), Err("invalid_snapshot"));
    for (state, reason) in [
        (Value::Null, "invalid_snapshot"),
        (json!({}), "invalid_dispatch_id"),
        (json!({"generation_dispatch_id":" "}), "invalid_dispatch_id"),
        (
            json!({"generation_dispatch_id":"another"}),
            "dispatch_mismatch",
        ),
        (
            json!({"generation_dispatch_id": 1, "phase":"pending"}),
            "invalid_dispatch_id",
        ),
    ] {
        assert_eq!(queued.check_dispatch(Some(&state)), Err(reason));
        let mut row: batch_generation_snapshot::ActiveModel = original.clone().into();
        row.workflow_runtime_state = Set(Some(state));
        let damaged = row.update(&db).await.unwrap();
        assert!(Plan::claim(&db, &queued, &task.user_id, 1).await.is_err());
        assert_eq!(snapshot().await.unwrap(), Some(damaged));
        assert_eq!(
            batch_generation_task::Entity::find_by_id(id)
                .one(&db)
                .await
                .unwrap()
                .as_ref(),
            Some(&task)
        );
    }
    let (state, changed) = recover_generation_task_if_needed(&db, task.clone())
        .await
        .unwrap();
    let (waiting, _) = state.into_parts();
    assert!(!changed);
    assert_eq!(waiting, task);

    let mut row: batch_generation_snapshot::ActiveModel = snapshot().await.unwrap().unwrap().into();
    row.updated_at = Set(task.created_at);
    let damaged = row.update(&db).await.unwrap();
    let (state, changed) = recover_generation_task_if_needed(&db, waiting)
        .await
        .unwrap();
    let (failed, retained) = state.into_parts();
    assert_eq!(retained.as_ref(), Some(&damaged));
    assert!(changed);
    assert_eq!(failed.status, "failed");
    assert!(failed
        .error_message
        .as_deref()
        .unwrap()
        .contains("启动超时"));
    assert_eq!(snapshot().await.unwrap().as_ref(), Some(&damaged));

    let fresh = Reset::from_resume_task_with_existing_runtime_state(
        &ResumeBatchGenerationCommandState::from_task(&failed),
        None,
        damaged.workflow_runtime_state,
    )
    .persist(&db)
    .await
    .unwrap();
    assert_ne!(queued, fresh);
    assert!(Plan::claim(&db, &queued, &task.user_id, 1).await.is_err());
    let _registration = Plan::claim(&db, &fresh, &task.user_id, 1).await.unwrap();
}

#[tokio::test]
async fn failed_claim_rolls_back_before_replacing_any_registration() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "claim-failed-checkpoint";
    let mut task = build_task("pending");
    task.id = id.into();
    task.user_id = "user-claim".into();
    let queued = super::GenerationTaskWrite::Create
        .persist(&db, id, task.into(), json!({"phase":"pending"}))
        .await
        .unwrap();
    let pending = batch_generation_task::Entity::find_by_id(id)
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let before = super::load_chapter_generation_snapshot(&db, id)
        .await
        .unwrap();
    let previous = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, id);
    db.execute_unprepared("CREATE TRIGGER reject_claim BEFORE UPDATE ON batch_generation_snapshots BEGIN SELECT RAISE(ABORT, 'claim rejected'); END").await.unwrap();
    let result =
        super::BatchGenerationRuntimePersistencePlan::claim(&db, &queued, "user-claim", 3).await;
    assert!(matches!(result, Err(error) if error.contains("claim rejected")));
    assert!(!previous.token().is_cancelled());
    assert!(previous.cleanup());
    assert_eq!(
        batch_generation_task::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap(),
        Some(pending)
    );
    assert_eq!(
        super::load_chapter_generation_snapshot(&db, id)
            .await
            .unwrap(),
        before
    );
}

#[tokio::test]
async fn duplicate_dispatch_preserves_running_task_and_cancellation_registration() {
    let db = crate::services::chapters::test_support::task_db().await;
    let id = "duplicate-dispatch";
    let task = seed_cancel_runtime_owner_fixture(&db, id, "user-5").await;
    let snapshot = batch_generation_snapshot::Entity::find_by_id(format!("snapshot-{id}"))
        .one(&db)
        .await
        .unwrap()
        .unwrap();
    let registration = global_cooperative_cancellation_registry()
        .register(CooperativeCancellationScope::BatchGeneration, id);
    let token = registration.token();
    dispatch_batch_generation_runtime(
        db.clone(),
        super::QueuedGeneration::for_test(id),
        BatchGenerationExecutionInput {
            user_id: "user-5".to_string(),
            chapter_ids: vec!["chapter-cancel-3".to_string()],
            target_word_count: 2500,
            compat_options: SingleChapterGenerationCompatOptions::default(),
            ai_config: AIConfig::default(),
            role_policy_context: None,
            candidate_gateway_config: test_candidate_gateway_config(),
        },
    )
    .await
    .unwrap();
    assert!(!token.is_cancelled());
    assert!(registration.cleanup());
    assert_eq!(
        batch_generation_task::Entity::find_by_id(id)
            .one(&db)
            .await
            .unwrap(),
        Some(task)
    );
    assert_eq!(
        batch_generation_snapshot::Entity::find_by_id(snapshot.id.clone())
            .one(&db)
            .await
            .unwrap(),
        Some(snapshot)
    );
}
