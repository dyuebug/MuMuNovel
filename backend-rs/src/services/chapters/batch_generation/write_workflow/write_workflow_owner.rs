use chrono::Utc;
use sea_orm::DatabaseConnection;
use serde_json::{json, Value};

use crate::services::chapters::batch_generation::runtime_state::build_batch_generation_runtime_state_owner_contract;
use crate::services::chapters::batch_generation::task_payload_base::build_chapter_batch_generation_task_payload_base_owner_contract;
use crate::services::chapters::candidate::route_gateway::ChapterCandidateRouteGatewayConfig;
use crate::services::chapters::generation::execution_contract::build_generation_execution_config_owner_contract;
use crate::services::chapters::generation::runtime::story_repair_quality_context_owner::build_story_repair_quality_context_owner_contract;
use crate::services::projects::manage::{ProjectAccessQueryError, ProjectService};

use super::{
    build_batch_generation_create_launch_owner_contract,
    build_batch_generation_request_prepare_owner_contract,
    create_launch_owner::BatchGenerationCreateLaunchPersistencePlan,
    BatchGenerationCreateWorkflowRequest, PrepareBatchGenerationCreateRequestError,
};

pub(crate) fn build_batch_generation_write_workflow_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_write_workflow_service",
        "scope": "batch_generation_create_write_workflow_persist_dispatch_and_response_payload",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/api/chapters/batch_generation.rs",
            "backend-rs/src/services/chapters/batch_generation/write_workflow.rs",
            "backend-rs/src/services/chapters/batch_generation/write_workflow/write_workflow_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/runtime_state.rs",
            "backend-rs/src/services/chapters/generation/runtime/story_repair_quality_context_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/task_payload_base.rs",
            "backend-rs/src/api/system/health.rs"
        ],
        "behavior_contract": {
            "create_entrypoints": [
                "build_batch_generation_create_workflow_request_from_route_payload",
                "BatchGenerationCreateLaunchPersistencePlan::prepare",
                "start_owned_batch_generation_write_workflow"
            ],
            "persistence_contract": [
                "BatchGenerationTaskPersistenceSeed::into_active_model",
                "BatchGenerationCreateLaunchPersistencePlan::persist_and_dispatch",
                "BatchGenerationQueuedSnapshotPlan::persist"
            ],
            "response_payload_entrypoints": [
                "BatchGenerationQueuedSnapshotPlan::into_create_response_payload"
            ],
            "runtime_dispatch": [
                "build_batch_generation_startup_snapshot_and_runtime_launch_input_from_runtime_state_seed",
                "dispatch_batch_generation_runtime",
                "ChapterCandidateRouteGatewayConfig"
            ],
            "runtime_state_seed_entrypoints": [
                "BatchGenerationCreateStartupRuntimeState::prepare",
                "BatchGenerationCreateStartupRuntimeState::from_recent_history_summary",
                "build_batch_generation_runtime_state_payload_from_parts",
                "build_batch_generation_runtime_state_payload_from_parts_with_explicit_payload"
            ],
            "response_payload_fields": [
                "batch_id",
                "project_id",
                "status",
                "message",
                "total_chapters",
                "completed_chapters",
                "failed_chapters",
                "current_chapter_id",
                "current_chapter_number",
                "estimated_time_minutes",
                "checkpoint",
                "candidate_gateway",
                "active_story_repair_payload",
                "quality_metrics_summary"
            ],
            "gateway_config": [
                "route/AppConfig supplied ChapterCandidateRouteGatewayConfig",
                "create workflow persists candidate_gateway into startup runtime state"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation::create_batch_generation",
            "chapter-batch-generation-active-gateway-smoke-rust",
            "chapter_batch_generation_runtime_state_service"
        ],
        "create_launch_owner_contract": build_batch_generation_create_launch_owner_contract(),
        "request_prepare_owner_contract": build_batch_generation_request_prepare_owner_contract(),
        "runtime_state_owner_contract": build_batch_generation_runtime_state_owner_contract(),
        "task_payload_owner_contract": build_chapter_batch_generation_task_payload_base_owner_contract(),
        "story_repair_quality_context_owner_contract": build_story_repair_quality_context_owner_contract(),
        "generation_execution_config_owner_contract": build_generation_execution_config_owner_contract(),
        "service_runtime_closeout_status": {
            "owner_profile": "phase5-batch-generation-owner",
            "batch_generation_manifest_probe_count": 11,
            "rust_manifest_probe_count": 11,
            "python_fallback_probe_count": 0,
            "create_route_owner": "chapter_batch_generation::create_batch_generation",
            "create_workflow_owner": "start_owned_batch_generation_write_workflow",
            "task_persistence_owner": "BatchGenerationTaskPersistenceSeed::into_active_model",
            "create_persistence_owner": "BatchGenerationCreateLaunchPersistencePlan::persist_and_dispatch",
            "runtime_dispatch_owner": "dispatch_batch_generation_runtime",
            "gateway_config_owner": "ChapterCandidateRouteGatewayConfig",
            "response_payload_owner": "BatchGenerationQueuedSnapshotPlan::into_create_response_payload",
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "batch-generation create workflow source-map package deleted; surviving Python closeout work is now limited to separate shared runtime/projection source-map packages",
            "status": "rust_batch_generation_write_workflow_owner_source_map_deleted"
        },
        "validation_boundary": [
            "cargo test chapter_batch_generation_write_workflow_service",
            "cargo test api::system::health",
            "python backend/tools/run_strangler_gateway_smoke.py --validate-manifest-only",
            "cargo check"
        ],
        "rollback_boundary": {
            "runtime_knob": "python_candidate_executor_fallback",
            "source_map_policy": "batch_generation_write_workflow_owner_is_rust_only_and_surviving_create_route_service_surfaces_are_tracked_by_external_batch_route_contracts",
            "python_bootstrap_status": "lazy_imported_and_registered_for_explicit_gateway_rollback_only",
            "python_fallback_removal_ready": true,
            "rollback_files": []
        }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CreateBatchGenerationWriteWorkflowError {
    Capacity(&'static str),
    ProjectAccess(ProjectAccessQueryError),
    Prepare(PrepareBatchGenerationCreateRequestError),
    Config(String),
    Internal(String),
}

pub(crate) async fn start_owned_batch_generation_write_workflow(
    db: &DatabaseConnection,
    project_id: &str,
    user_id: &str,
    request: BatchGenerationCreateWorkflowRequest,
    candidate_gateway_config: ChapterCandidateRouteGatewayConfig,
) -> Result<Value, CreateBatchGenerationWriteWorkflowError> {
    ProjectService::ensure_owned_access(db, project_id, user_id)
        .await
        .map_err(CreateBatchGenerationWriteWorkflowError::ProjectAccess)?;
    BatchGenerationCreateLaunchPersistencePlan::prepare(
        db,
        project_id,
        user_id,
        request,
        candidate_gateway_config,
    )
    .await?
    .persist_and_dispatch(db, Utc::now().naive_utc())
    .await
}
