use super::{
    chapter_batch_generation_active_gateway_smoke, chapter_candidate_route_gateway_smoke,
    chapter_regeneration_stream_workflow_smoke, chapter_single_generation_active_gateway_smoke,
    readiness_check, release_readiness_check, rust_migration_noop_executor_smoke,
    CHAPTER_BATCH_GENERATION_ACTIVE_GATEWAY_SMOKE_ROUTE,
    CHAPTER_CANDIDATE_ROUTE_GATEWAY_SMOKE_ROUTE, CHAPTER_REGENERATION_STREAM_WORKFLOW_SMOKE_ROUTE,
    CHAPTER_SINGLE_GENERATION_ACTIVE_GATEWAY_SMOKE_ROUTE, RUST_MIGRATION_NOOP_EXECUTOR_SMOKE_ROUTE,
};
use crate::config::{AppConfig, AppRuntimeMode};
use crate::services::schema_migration_metadata_service::{
    postgres_revision_catalog, POSTGRES_ALEMBIC_HEAD,
};
use axum::http::StatusCode;
use axum::Extension;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Statement};
use serde_json::json;

#[test]
fn should_keep_chapter_candidate_route_gateway_smoke_route_public_path() {
    assert_eq!(
        CHAPTER_CANDIDATE_ROUTE_GATEWAY_SMOKE_ROUTE,
        "/health/chapter-candidate-route-gateway-smoke"
    );
    assert_eq!(
        CHAPTER_SINGLE_GENERATION_ACTIVE_GATEWAY_SMOKE_ROUTE,
        "/health/chapter-single-generation-active-gateway-smoke"
    );
    assert_eq!(
        CHAPTER_BATCH_GENERATION_ACTIVE_GATEWAY_SMOKE_ROUTE,
        "/health/chapter-batch-generation-active-gateway-smoke"
    );
    assert_eq!(
        CHAPTER_REGENERATION_STREAM_WORKFLOW_SMOKE_ROUTE,
        "/health/chapter-regeneration-stream-workflow-smoke"
    );
    assert_eq!(
        RUST_MIGRATION_NOOP_EXECUTOR_SMOKE_ROUTE,
        "/health/rust-migration-noop-executor-smoke"
    );
}

#[test]
fn should_keep_single_generation_manifest_on_real_rust_owner_chain() {
    let manifest = include_str!("../../../../deploy/strangler-gateway-probes.json");

    for owner in [
        "chapter_single_generation_stream_workflow_service",
        "chapter_single_generation_runtime_restore_workflow_service",
        "chapter_single_generation_runtime_state_service",
    ] {
        assert!(
            manifest.contains(owner),
            "single-generation manifest must keep real Rust owner: {owner}"
        );
    }

    for retired_owner in [
        "chapter_single_generation_stream_success_response_service",
        "chapter_single_generation_background_response_service",
        "chapter_single_generation_terminal_state_service",
    ] {
        assert!(
            !manifest.contains(retired_owner),
            "single-generation manifest must not reference retired forwarding-only owner: {retired_owner}"
        );
    }
}

#[tokio::test]
async fn should_fail_release_readiness_closed_for_non_postgres_storage_evidence() {
    let db = setup_schema_migration_smoke_db(POSTGRES_ALEMBIC_HEAD).await;

    let (status, axum::Json(body)) = release_readiness_check(Some(Extension(db))).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "not_ready");
    assert_eq!(body["readiness_scope"], "production_release");
    assert_eq!(body["runtime_ready"], true);
    assert_eq!(body["release_ready"], false);
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["status"],
        "not_applicable_non_postgres"
    );
}

#[tokio::test]
async fn should_report_ready_when_live_alembic_head_matches_catalog() {
    let db = setup_schema_migration_smoke_db(POSTGRES_ALEMBIC_HEAD).await;

    let (status, axum::Json(body)) = readiness_check(Some(Extension(db))).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ready");
    assert_eq!(body["readiness_scope"], "runtime");
    assert_eq!(body["runtime_ready"], true);
    assert_eq!(body["release_ready"], false);
    assert_eq!(body["checks"]["database"]["healthy"], true);
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["status"],
        "head_matches"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["matches_catalog_head"],
        true
    );
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["status"],
        "not_applicable_non_postgres"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["required_for_readiness"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["allows_readiness"],
        true
    );
}

#[tokio::test]
async fn should_report_not_ready_when_live_alembic_head_mismatches_catalog() {
    let db = setup_schema_migration_smoke_db("old_revision").await;

    let (status, axum::Json(body)) = readiness_check(Some(Extension(db))).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "not_ready");
    assert_eq!(body["checks"]["database"]["healthy"], true);
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["status"],
        "head_mismatch"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["matches_catalog_head"],
        false
    );
}

#[tokio::test]
async fn should_expose_schema_migration_metadata_in_readiness_payload() {
    let (status, axum::Json(body)) = readiness_check(None).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "not_ready");
    assert_eq!(body["checks"]["startup"]["ready"], true);
    assert_eq!(body["checks"]["database"]["healthy"], false);
    assert_eq!(
        body["checks"]["schema_migration"]["owner"],
        "schema_migration_metadata_service"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["production_migration_mode"],
        "explicit_rust_db_migrator_before_rust_startup"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["startup_schema_sync_allowed"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["python_boundary"]["status"],
        "migration_wrapper_deleted_after_rust_migrator_cutover"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["python_boundary"]["migration_runner"],
        "deleted"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["python_boundary"]["migrator_metadata_package"],
        "backend/migrator_app/models"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["python_boundary"]["model_registry_helper"],
        "backend/migrator_app/models/__init__.py"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["python_boundary"]["docker_service"],
        "none"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_boundary"]["migration_command"],
        "migration-executor"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_boundary"]["migration_smoke_command"],
        "migration-needed-executor-smoke"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["postgres_revision_catalog"]["revision_count"],
        json!(postgres_revision_catalog().len())
    );
    assert_eq!(
        body["checks"]["schema_migration"]["postgres_revision_catalog"]["head"],
        POSTGRES_ALEMBIC_HEAD
    );
    assert_eq!(
        body["checks"]["schema_migration"]["postgres_revision_catalog"]["execution_ready"],
        true
    );
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["status"],
        "not_checked"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["expected_head"],
        POSTGRES_ALEMBIC_HEAD
    );
    assert_eq!(
        body["checks"]["schema_migration"]["live_database_head"]["matches_catalog_head"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["status"],
        "not_checked_database_unavailable"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["auth_password_hash_storage"]["allows_readiness"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_migration_executor"]["status"],
        "blocked_live_head_not_checked"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_migration_executor"]["execution_mode"],
        "read_only_preflight_no_ddl"
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_migration_executor"]["ddl_execution_enabled"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["rust_migration_executor"]
            ["can_replace_python_migrator"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["exit_readiness"]["python_migrator_still_required"],
        false
    );
    assert_eq!(
        body["checks"]["schema_migration"]["exit_readiness"]["python_zero_ready"],
        true
    );
    assert_eq!(
        body["checks"]["schema_migration"]["exit_readiness"]["rust_owned_migration_executor_ready"],
        true
    );
}

#[tokio::test]
async fn should_keep_rust_migration_noop_executor_smoke_disabled_by_default() {
    let db = setup_schema_migration_smoke_db(POSTGRES_ALEMBIC_HEAD).await;
    let config = schema_migration_smoke_config(false);

    let (status, axum::Json(body)) =
        rust_migration_noop_executor_smoke(Some(Extension(db)), Some(Extension(config))).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["ok"], false);
    assert_eq!(body["status"], "disabled_by_config");
    assert_eq!(body["gate_enabled"], false);
    assert_eq!(body["ddl_executed"], false);
    assert_eq!(body["rollback_boundary"], "python_db_migrator_alembic");
}

#[tokio::test]
async fn should_pass_rust_migration_noop_executor_smoke_for_matching_head_when_gated() {
    let db = setup_schema_migration_smoke_db(POSTGRES_ALEMBIC_HEAD).await;
    let config = schema_migration_smoke_config(true);

    let (status, axum::Json(body)) =
        rust_migration_noop_executor_smoke(Some(Extension(db)), Some(Extension(config))).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["ok"], true);
    assert_eq!(body["status"], "noop_executor_smoke_passed");
    assert_eq!(body["gate_enabled"], true);
    assert_eq!(body["ddl_executed"], false);
    assert_eq!(body["live_head"], POSTGRES_ALEMBIC_HEAD);
    assert_eq!(body["blockers"], json!([]));
}

#[tokio::test]
async fn should_block_rust_migration_noop_executor_smoke_for_mismatched_head() {
    let db = setup_schema_migration_smoke_db("old_revision").await;
    let config = schema_migration_smoke_config(true);

    let (status, axum::Json(body)) =
        rust_migration_noop_executor_smoke(Some(Extension(db)), Some(Extension(config))).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["ok"], false);
    assert_eq!(body["status"], "blocked_by_preflight");
    assert_eq!(body["gate_enabled"], true);
    assert_eq!(body["ddl_executed"], false);
    assert_eq!(body["live_head"], "old_revision");
}

async fn setup_schema_migration_smoke_db(version_num: &str) -> DatabaseConnection {
    let db = Database::connect("sqlite::memory:")
        .await
        .expect("connect sqlite memory db");
    db.execute(Statement::from_string(
        db.get_database_backend(),
        "CREATE TABLE alembic_version (version_num VARCHAR(64) NOT NULL)".to_string(),
    ))
    .await
    .expect("create alembic_version table");
    db.execute(Statement::from_sql_and_values(
        db.get_database_backend(),
        "INSERT INTO alembic_version (version_num) VALUES (?)",
        [version_num.into()],
    ))
    .await
    .expect("insert alembic version");
    db
}

fn schema_migration_smoke_config(enabled: bool) -> AppConfig {
    AppConfig {
        app_host: "127.0.0.1".to_string(),
        app_port: 8001,
        app_name: "MuMuNovel".to_string(),
        app_version: "test".to_string(),
        database_url: "sqlite::memory:".to_string(),
        database_pool_size: 1,
        enable_startup_schema_sync: false,
        log_level: "info".to_string(),
        debug: true,
        runtime_mode: AppRuntimeMode::Development,
        cors_origins: "*".to_string(),
        jwt_secret: "test-secret".to_string(),
        static_dir: "../backend/static".to_string(),
        local_auth_enabled: true,
        local_auth_username: "admin".to_string(),
        local_auth_password: "password".to_string(),
        local_auth_display_name: "本地管理员".to_string(),
        linuxdo_client_id: String::new(),
        linuxdo_client_secret: String::new(),
        linuxdo_redirect_uri: String::new(),
        frontend_url: "http://localhost".to_string(),
        session_expire_minutes: 120,
        session_refresh_threshold_minutes: 30,
        chapter_candidate_rust_executor_enabled: true,
        chapter_candidate_rust_executor_fallback_on_error: true,
        chapter_candidate_rust_executor_disabled_reason: String::new(),
        chapter_candidate_rust_executor_rollback_boundary: "python_candidate_executor_fallback"
            .to_string(),
        rust_migration_noop_executor_smoke_enabled: enabled,
    }
}

#[tokio::test]
async fn should_expose_chapter_candidate_route_gateway_smoke_payload() {
    let (status, axum::Json(body)) = chapter_candidate_route_gateway_smoke().await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["owner"], "rust");
    assert_eq!(body["route_group"], "chapters");
    assert_eq!(body["probe_count"], 3);
    assert_eq!(
        body["rollback_boundary"],
        "python_candidate_executor_fallback"
    );
    assert_eq!(
        body["probes"][0]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][0]["result"]["gateway_consumed"], true);
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["owner_scope"],
        "candidate_executor_route_gateway_cutover"
    );
    assert!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"]
            .as_array()
            .expect("covered rust owners")
            .iter()
            .any(|owner| owner == "chapter_candidate_executor_production_adapter_service")
    );
    assert!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"]
            .as_array()
            .expect("covered rust owners")
            .iter()
            .any(|owner| owner
                == "chapter_candidate_executor_production_adapter_service::quality_adapter_owner")
    );
    assert!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"]
            .as_array()
            .expect("covered rust owners")
            .iter()
            .any(|owner| owner == "chapter_candidate_generation_service")
    );
    assert!(
        !body["probes"][0]["readiness_evidence"]["covered_rust_owners"]
            .as_array()
            .expect("covered rust owners")
            .iter()
            .any(|owner| owner == "chapter_candidate_provider_stream_service")
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["runtime_owner_chain"]["generation"],
        "generate_candidate_pool_workflow"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["wiring_readiness"]["stage_count"],
        9
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["wiring_readiness"]
            ["external_formula_dependency_count"],
        0
    );
    assert_eq!(
        body["probes"][1]["name"],
        "chapter-candidate-route-gateway-fallback-freeze-candidate"
    );
    assert_eq!(
        body["probes"][1]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][1]["fallback_applied"], false);
    assert_eq!(
        body["probes"][1]["readiness_evidence"]["fallback_shrink_readiness"]
            ["fallback_freeze_config_validated"],
        true
    );
    assert_eq!(body["probes"][2]["execution_path"], "python_fallback");
    assert_eq!(body["probes"][2]["fallback_applied"], true);
    assert_eq!(
        body["probes"][2]["readiness_evidence"]["gateway"]["disabled_reason"],
        "smoke probe forces python fallback"
    );
}

#[tokio::test]
async fn should_expose_chapter_single_generation_active_gateway_smoke_payload() {
    let (status, axum::Json(body)) = chapter_single_generation_active_gateway_smoke().await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["owner"], "rust");
    assert_eq!(body["route_group"], "chapter_single_generation");
    assert_eq!(body["probe_count"], 2);
    assert_eq!(
        body["rollback_boundary"],
        "legacy_single_generation_direct_ai"
    );
    assert_eq!(
        body["probes"][0]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][0]["result"]["gateway_consumed"], true);
    assert_eq!(body["probes"][0]["content"], "Rust 候选章节正文。");
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["owner_scope"],
        "active_route_gateway_stream_background_runtime_terminal"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"][0],
        "chapter_generation_routes"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"][2],
        "chapter_single_generation_prepare_service"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["covered_rust_owners"][3],
        "chapter_single_generation_stream_workflow_service"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["python_source_map"]
            .as_array()
            .expect("python source map")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["active_route_gateway_config"]
            ["stream_route_consumes_gateway_config"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["python_source_map_policy"]["status"],
        "source_map_only"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["rollback_policy"]["manifest_owner_baseline"],
        "rust = 131, python-fallback = 0"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["runtime_owner_chain"]["prepare_request"],
        "prepare_single_chapter_generation_request_from_route_payload"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["runtime_owner_chain"]["runtime_generation"],
        "SingleGenerationRuntimeLaunchInput::execute_generation_with_gateway_config"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["background_response"]["status"],
        "pending"
    );
    assert_eq!(
        body["probes"][1]["name"],
        "chapter-single-generation-active-gateway-fallback-freeze-candidate"
    );
    assert_eq!(
        body["probes"][1]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][1]["fallback_applied"], false);
    assert_eq!(
        body["probes"][1]["readiness_evidence"]["fallback_shrink_readiness"]
            ["active_route_smoke_consumes_freeze_candidate"],
        true
    );
    assert_eq!(
        body["probes"][1]["readiness_evidence"]["fallback_shrink_readiness"]
            ["python_fallback_removal_ready"],
        true
    );
}

#[tokio::test]
async fn should_expose_chapter_batch_generation_active_gateway_smoke_payload() {
    let (status, axum::Json(body)) = chapter_batch_generation_active_gateway_smoke().await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["owner"], "rust");
    assert_eq!(body["route_group"], "chapter_batch_generation");
    assert_eq!(body["probe_count"], 2);
    assert_eq!(
        body["rollback_boundary"],
        "python_candidate_executor_fallback"
    );
    assert_eq!(
        body["probes"][0]["name"],
        "chapter-batch-generation-active-gateway-rust-owner"
    );
    assert_eq!(
        body["probes"][0]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][0]["fallback_applied"], false);
    assert_eq!(body["probes"][0]["result"]["gateway_consumed"], true);
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["owner_scope"],
        "batch_active_route_gateway_create_status_stream_resume"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["active_route_gateway_config"]
            ["create_route_consumes_gateway_config"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["active_route_gateway_config"]
            ["resume_route_consumes_gateway_config"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["selected_candidate_stream"]
            ["snapshot_event_count"],
        3
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["selected_candidate_stream"]
            ["chunk_event_projected"],
        true
    );
    assert_eq!(
        body["probes"][1]["name"],
        "chapter-batch-generation-active-gateway-fallback-freeze-candidate"
    );
    assert_eq!(
        body["probes"][1]["execution_path"],
        "rust_candidate_executor"
    );
    assert_eq!(body["probes"][1]["fallback_applied"], false);
    assert_eq!(
        body["probes"][1]["readiness_evidence"]["active_route_gateway_config"]
            ["fallback_on_rust_error"],
        false
    );
    assert_eq!(
        body["probes"][1]["readiness_evidence"]["fallback_shrink_readiness"]
            ["python_fallback_removal_ready"],
        true
    );
}

#[tokio::test]
async fn should_expose_chapter_regeneration_stream_workflow_smoke_payload() {
    let (status, axum::Json(body)) = chapter_regeneration_stream_workflow_smoke().await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["owner"], "rust");
    assert_eq!(body["route_group"], "chapter_regeneration");
    assert_eq!(body["probe_count"], 1);
    assert_eq!(
        body["rollback_boundary"],
        "chapter_regeneration_python_source_map"
    );
    assert_eq!(
        body["probes"][0]["name"],
        "chapter-regeneration-stream-workflow-rust-owner"
    );
    assert_eq!(
        body["probes"][0]["execution_path"],
        "rust_regeneration_stream_workflow_owner"
    );
    assert_eq!(body["probes"][0]["fallback_applied"], false);
    assert_eq!(
        body["probes"][0]["result"]["full_stream_owner_consumed"],
        true
    );
    assert_eq!(
        body["probes"][0]["result"]["partial_stream_owner_consumed"],
        true
    );
    assert_eq!(
        body["probes"][0]["result"]["deterministic_business_sse_smoke"],
        true
    );
    assert_eq!(
        body["probes"][0]["result"]["source_map_freeze_candidate_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["runtime_state"]["deterministic_business_sse_smoke"],
        true
    );
    assert_eq!(
        body["probes"][0]["runtime_state"]["source_map_freeze_candidate_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["runtime_state"]["full_module_freeze_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]["full_module_freeze_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]
            ["source_map_freeze_candidate_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]
            ["deterministic_business_sse_smoke"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["python_source_map"]
            .as_array()
            .expect("regeneration python source map")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]["freeze_scope"],
        "chapter_regeneration_route_package_source_map_surface"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]
            ["stream_orchestration_source_maps"]
            .as_array()
            .expect("stream orchestration source maps")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]["prepare_owner_source_maps"]
            .as_array()
            .expect("prepare owner source maps")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]
            ["shared_prepare_dependency_source_maps"]
            .as_array()
            .expect("shared prepare dependency source maps")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]
            ["shared_context_compaction_source_maps"]
            .as_array()
            .expect("shared context compaction source maps")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["source_map_policy"]["query_owner_source_maps"]
            .as_array()
            .expect("query owner source maps")
            .len(),
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]["owner"],
        "chapter_regeneration_prepare_service"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["owner_profile"],
        "phase5-chapter-regeneration-owner"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["regeneration_manifest_probe_count"],
        13
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["python_fallback_probe_count"],
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["prepare_owner_contract"]
            ["service_runtime_closeout_status"]["status"],
        "rust_chapter_regeneration_prepare_owner_direct_package_closed_out"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]["owner"],
        "chapter_candidate_output_service"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["owner"],
        "chapter_candidate_runtime_state_service"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["owner_profiles"][2],
        "phase5-chapter-regeneration-owner"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["single_generation_manifest_probe_count"],
        6
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["batch_generation_manifest_probe_count"],
        11
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["regeneration_manifest_probe_count"],
        13
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["python_fallback_probe_count"],
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]
            ["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["candidate_runtime_state_owner_contract"]["service_runtime_closeout_status"]["status"],
        "rust_chapter_candidate_runtime_state_owner_source_map_deleted"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["owner_profiles"][2],
        "phase5-chapter-regeneration-owner"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["single_generation_manifest_probe_count"],
        6
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["batch_generation_manifest_probe_count"],
        11
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["regeneration_manifest_probe_count"],
        13
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["python_fallback_probe_count"],
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["candidate_output_owner_contract"]
            ["service_runtime_closeout_status"]["status"],
        "rust_chapter_candidate_output_owner_executor_source_map_deleted"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]["owner_profile"],
        "phase5-chapter-regeneration-owner"
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]
            ["regeneration_manifest_probe_count"],
        13
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]
            ["rust_manifest_probe_count"],
        13
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]
            ["python_fallback_probe_count"],
        0
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]
            ["source_map_closeout_ready"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]
            ["physical_python_closeout_completed"],
        true
    );
    assert_eq!(
        body["probes"][0]["readiness_evidence"]["service_runtime_closeout_status"]["status"],
        "rust_chapter_regeneration_stream_workflow_owner_after_route_shell_delete"
    );
}
