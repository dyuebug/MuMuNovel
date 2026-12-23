use crate::services::accounts::auth::Claims;
use crate::services::story::inspiration::{
    GenerateOptionsRequest, InspirationService, QuickGenerateRequest, RefineOptionsRequest,
};
use axum::{extract::Extension, http::StatusCode, response::Json, routing::post, Router};
use sea_orm::DatabaseConnection;
use serde_json::{json, Value};

const INSPIRATION_GENERATE_OPTIONS_ROUTE: &str = "/inspiration/generate-options";
const INSPIRATION_REFINE_OPTIONS_ROUTE: &str = "/inspiration/refine-options";
const INSPIRATION_QUICK_GENERATE_ROUTE: &str = "/inspiration/quick-generate";

#[cfg(test)]
fn build_inspiration_route_owner_contract() -> Value {
    json!({
        "owner": "inspiration",
        "rust_owner": "backend-rs/src/api/story/inspiration.rs",
        "routes": {
            "generate_options": INSPIRATION_GENERATE_OPTIONS_ROUTE,
            "refine_options": INSPIRATION_REFINE_OPTIONS_ROUTE,
            "quick_generate": INSPIRATION_QUICK_GENERATE_ROUTE
        },
        "methods": {
            "generate_options": ["POST"],
            "refine_options": ["POST"],
            "quick_generate": ["POST"]
        },
        "service_owners": [
            "backend-rs/src/services/story/inspiration.rs",
            "backend-rs/src/services/generation/client.rs",
            "backend-rs/src/services/prompts/prompt_template.rs",
            "backend-rs/src/services/system/settings.rs",
            "backend-rs/src/ai/service.rs"
        ],
        "readiness_probes": [
            "inspiration-generate-options-auth-guard-rust",
            "inspiration-quick-generate-auth-guard-rust",
            "inspiration-configure-mock-openai-business-rust",
            "inspiration-generate-options-business-rust",
            "inspiration-refine-options-business-rust",
            "inspiration-quick-generate-business-rust"
        ],
        "owner_profile": {
            "name": "phase5-inspiration-business-owner",
            "business_probes": [
                "inspiration-configure-mock-openai-business-rust",
                "inspiration-generate-options-business-rust",
                "inspiration-refine-options-business-rust",
                "inspiration-quick-generate-business-rust"
            ],
            "python_fallback_probe_count": 0
        },
        "business_smoke_status": {
            "owner_profile": "phase5-inspiration-business-owner",
            "readiness_probe_count": 6,
            "business_probe_count": 4,
            "auth_guard_probe_count": 2,
            "fixture_probe_count": 0,
            "python_fallback_probe_count": 0,
            "status": "covered_by_dedicated_rust_owner_profile"
        },
        "source_map_files": [],
        "next_cutover_gate": "inspiration route source-map shell deleted; surviving Python closeout work is outside this route group",
        "migration_policy": "Inspiration route business smoke is covered by phase5-inspiration-business-owner; the Python route shell is no longer registered in app bootstrap, the legacy web-research runtime has moved to test-support only, and the active Rust owner now consumes bundled system template data, rendering, and sync-rule metadata directly. The surviving Python prompt closeout work now sits outside this direct route-group boundary.",
        "rollback_boundary": {
            "source_map_policy": "inspiration_route_source_map_deleted_no_remaining_route_group_python_source_map_hold",
            "source_map_freeze_candidate_ready": true,
            "full_module_freeze_ready": true,
            "python_fallback_removal_ready": true,
            "remaining_blockers": [],
            "freeze_reason": "phase5-inspiration-business-owner covers mock OpenAI configuration, generate-options, refine-options, and quick-generate probes with zero Python fallback probes; the Python inspiration route shell has been removed from app bootstrap, the legacy web-research runtime has exited the production services directory, and the active Rust owner now consumes bundled system template data, rendering, and sync-rule metadata directly, so no direct Python route-group source-map hold remains."
        }
    })
}

fn inspiration_error_status(detail: &str) -> StatusCode {
    let lower = detail.to_lowercase();
    let is_bad_request = lower.contains("api key")
        || lower.contains("base url")
        || lower.contains("invalid token")
        || lower.contains("unauthorized")
        || lower.contains("authentication")
        || detail.contains("用户设置不存在")
        || detail.contains("请先在设置")
        || detail.contains("缺少有效")
        || detail.contains("配置")
        || detail.contains("密钥");

    if is_bad_request {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    }
}

fn inspiration_response(
    result: Result<Value, String>,
    action: &str,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    result.map(Json).map_err(|error| {
        let detail = format!("{action}失败: {error}");
        (
            inspiration_error_status(&detail),
            Json(json!({ "detail": detail })),
        )
    })
}

async fn generate_options(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<GenerateOptionsRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let result = InspirationService::generate_options(&db, &claims.sub, &body).await;
    inspiration_response(result, "生成选项")
}

async fn refine_options(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<RefineOptionsRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let result = InspirationService::refine_options(&db, &claims.sub, &body).await;
    inspiration_response(result, "生成选项")
}

async fn quick_generate(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<QuickGenerateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let result = InspirationService::quick_generate(&db, &claims.sub, &body).await;
    inspiration_response(result, "智能补全")
}

pub fn routes() -> Router {
    Router::new()
        .route(INSPIRATION_GENERATE_OPTIONS_ROUTE, post(generate_options))
        .route(INSPIRATION_REFINE_OPTIONS_ROUTE, post(refine_options))
        .route(INSPIRATION_QUICK_GENERATE_ROUTE, post(quick_generate))
}

#[cfg(test)]
mod tests {
    use axum::http::StatusCode;
    use serde_json::json;

    use super::{
        build_inspiration_route_owner_contract, inspiration_error_status,
        INSPIRATION_GENERATE_OPTIONS_ROUTE, INSPIRATION_QUICK_GENERATE_ROUTE,
        INSPIRATION_REFINE_OPTIONS_ROUTE,
    };

    #[test]
    fn inspiration_response_keeps_status_and_detail() {
        let (status, body) =
            super::inspiration_response(Err("缺少密钥".into()), "智能补全").unwrap_err();
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body.0["detail"], "智能补全失败: 缺少密钥");
    }

    #[test]
    fn should_publish_inspiration_route_owner_contract() {
        let contract = build_inspiration_route_owner_contract();

        assert_eq!(contract["owner"], "inspiration");
        assert_eq!(
            contract["rust_owner"],
            "backend-rs/src/api/story/inspiration.rs"
        );
        assert_eq!(
            contract["routes"]["generate_options"],
            INSPIRATION_GENERATE_OPTIONS_ROUTE
        );
        assert_eq!(
            contract["routes"]["refine_options"],
            INSPIRATION_REFINE_OPTIONS_ROUTE
        );
        assert_eq!(
            contract["routes"]["quick_generate"],
            INSPIRATION_QUICK_GENERATE_ROUTE
        );
        let readiness_probes = contract["readiness_probes"].as_array().unwrap();
        assert_eq!(readiness_probes.len(), 6);
        assert_eq!(
            readiness_probes.last().unwrap(),
            "inspiration-quick-generate-business-rust"
        );
        assert_eq!(contract["source_map_files"].as_array().unwrap().len(), 0);
        assert_eq!(
            contract["owner_profile"]["name"],
            "phase5-inspiration-business-owner"
        );
        let business_probes = contract["owner_profile"]["business_probes"]
            .as_array()
            .unwrap();
        assert_eq!(business_probes.len(), 4);
        assert!(business_probes
            .iter()
            .any(|probe| probe == "inspiration-refine-options-business-rust"));
        assert_eq!(contract["owner_profile"]["python_fallback_probe_count"], 0);
        assert_eq!(
            contract["business_smoke_status"]["status"],
            "covered_by_dedicated_rust_owner_profile"
        );
        assert_eq!(
            contract["business_smoke_status"]["readiness_probe_count"],
            json!(6)
        );
        assert_eq!(
            contract["business_smoke_status"]["business_probe_count"],
            json!(4)
        );
        assert_eq!(
            contract["business_smoke_status"]["auth_guard_probe_count"],
            json!(2)
        );
        assert_eq!(
            contract["business_smoke_status"]["fixture_probe_count"],
            json!(0)
        );
        assert_eq!(
            contract["business_smoke_status"]["python_fallback_probe_count"],
            json!(0)
        );
        assert_eq!(
            contract["next_cutover_gate"],
            "inspiration route source-map shell deleted; surviving Python closeout work is outside this route group"
        );
        assert!(contract["migration_policy"]
            .as_str()
            .unwrap()
            .contains("phase5-inspiration-business-owner"));
        assert!(contract["migration_policy"]
            .as_str()
            .unwrap()
            .contains("surviving Python prompt closeout work now sits outside this direct route-group boundary"));
        assert_eq!(
            contract["rollback_boundary"]["source_map_freeze_candidate_ready"],
            true
        );
        assert_eq!(
            contract["rollback_boundary"]["full_module_freeze_ready"],
            true
        );
        assert_eq!(
            contract["rollback_boundary"]["python_fallback_removal_ready"],
            true
        );
        assert_eq!(
            contract["rollback_boundary"]["remaining_blockers"],
            json!([])
        );
    }

    #[test]
    fn should_keep_inspiration_route_group_paths_stable() {
        assert_eq!(
            INSPIRATION_GENERATE_OPTIONS_ROUTE,
            "/inspiration/generate-options"
        );
        assert_eq!(
            INSPIRATION_REFINE_OPTIONS_ROUTE,
            "/inspiration/refine-options"
        );
        assert_eq!(
            INSPIRATION_QUICK_GENERATE_ROUTE,
            "/inspiration/quick-generate"
        );
    }

    #[test]
    fn should_map_configuration_errors_to_bad_request() {
        assert_eq!(
            inspiration_error_status("生成选项失败: api key missing"),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            inspiration_error_status("智能补全失败: 请先在设置中配置模型"),
            StatusCode::BAD_REQUEST
        );
    }
}
