use axum::{extract::Extension, http::StatusCode, response::Json, routing::post, Router};
use chrono::Utc;
use sea_orm::{ActiveModelTrait, DatabaseConnection, Set};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::generation_history;
use crate::services::accounts::auth::Claims;
use crate::services::{
    books::polish_generation::{generate_book_polish_candidate, BookPolishGenerationRequest},
    system::settings::SettingsService,
};

const POLISH_TEXT_ROUTE: &str = "/polish";
const POLISH_BATCH_ROUTE: &str = "/polish/batch";

struct PolishService;

#[derive(Debug, Clone, Copy, PartialEq)]
struct PolishExecutionOptions<'a> {
    style: Option<&'a str>,
    focus_mode: &'a str,
    preserve_paragraphs: bool,
    retain_hooks: bool,
    provider_override: Option<&'a str>,
    model_override: Option<&'a str>,
    temperature_override: Option<f64>,
}

impl<'a> PolishExecutionOptions<'a> {
    fn from_request(request: &'a PolishRequest) -> Self {
        Self {
            style: request.style.as_deref(),
            focus_mode: &request.focus_mode,
            preserve_paragraphs: request.preserve_paragraphs,
            retain_hooks: request.retain_hooks,
            provider_override: request.provider.as_deref(),
            model_override: request.model.as_deref(),
            temperature_override: request.temperature,
        }
    }

    fn from_batch_request(request: &'a PolishBatchRequest) -> Self {
        Self {
            style: request.style.as_deref(),
            focus_mode: &request.focus_mode,
            preserve_paragraphs: request.preserve_paragraphs,
            retain_hooks: request.retain_hooks,
            provider_override: request.provider.as_deref(),
            model_override: request.model.as_deref(),
            temperature_override: request.temperature,
        }
    }

    async fn resolve_ai_config(
        self,
        db: &DatabaseConnection,
        user_id: &str,
    ) -> Result<crate::ai::AIConfig, String> {
        SettingsService::build_ai_config(
            db,
            user_id,
            self.provider_override,
            self.model_override,
            self.temperature_override,
        )
        .await
    }

    fn generation_request<'request>(
        &'request self,
        original_text: &'request str,
    ) -> BookPolishGenerationRequest<'request> {
        BookPolishGenerationRequest::new(
            original_text,
            self.style,
            self.focus_mode,
            self.preserve_paragraphs,
            self.retain_hooks,
        )
    }
}

#[cfg(test)]
fn build_polish_route_owner_contract() -> Value {
    json!({
        "owner": "polish",
        "rust_owner": "backend-rs/src/api/books/polish.rs",
        "routes": {
            "polish_text": POLISH_TEXT_ROUTE,
            "polish_batch": POLISH_BATCH_ROUTE
        },
        "methods": {
            "polish_text": ["POST"],
            "polish_batch": ["POST"]
        },
        "service_owners": [
            "backend-rs/src/api/books/polish.rs",
            "backend-rs/src/services/prompts/prompt_template.rs",
            "backend-rs/src/services/system/settings.rs",
            "backend-rs/src/ai/service.rs",
            "backend-rs/src/ai/config.rs",
            "backend-rs/src/models/generation_history.rs"
        ],
        "readiness_probes": [
            "polish-text-auth-guard-rust",
            "polish-batch-auth-guard-rust",
            "polish-configure-mock-openai-business-rust",
            "polish-text-business-rust",
            "polish-batch-business-rust"
        ],
        "owner_profile": {
            "name": "phase5-polish-business-owner",
            "business_probes": [
                "polish-configure-mock-openai-business-rust",
                "polish-text-business-rust",
                "polish-batch-business-rust"
            ],
            "python_fallback_probe_count": 0
        },
        "business_smoke_status": {
            "owner_profile": "phase5-polish-business-owner",
            "readiness_probe_count": 5,
            "business_probe_count": 3,
            "auth_guard_probe_count": 2,
            "fixture_probe_count": 0,
            "python_fallback_probe_count": 0,
            "status": "covered_by_dedicated_rust_owner_profile"
        },
        "source_map_files": [
            "backend/migrator_app/models/generation_history.py"
        ],
        "next_cutover_gate": "explicit polish generation_history source-map freeze/delete/repoint approval with same-round rollback policy",
        "migration_policy": "Polish route business smoke is covered by phase5-polish-business-owner; the Python route shell and schema shell are no longer part of the surviving Python API surface, the legacy ai_service compatibility shim has already been physically deleted, and the route-facing AI_DENOISING prompt template definition/render path now lives in Rust PromptTemplateService plus bundled system_templates_data.json. The old Python generation-history runtime-store service file is also physically deleted, and the remaining closeout work is now limited to the shared generation_history model source-map contract under one explicit freeze/delete/repoint approval with same-round rollback policy.",
        "behavior_contract": {
            "text_alias": "original_text accepts the legacy text alias",
            "empty_text_error": "original_text or text empty returns 400",
            "batch_empty_error": "empty batch texts return 400",
            "project_history": "single polish writes generation_history when project_id is present; batch keeps legacy no-history behavior"
        },
        "rollback_boundary": {
            "source_map_policy": "polish_route_source_map_deleted_remaining_generation_history_model_only",
            "source_map_freeze_candidate_ready": true,
            "full_module_freeze_ready": true,
            "python_bootstrap_status": "polish_route_runtime_registration_deleted_no_python_route_shell_remains",
            "python_route_files_status": "polish_route_source_map_deleted_remaining_generation_history_model_only",
            "python_fallback_removal_ready": true,
            "remaining_blockers": [],
            "freeze_reason": "Rust polish route group has dedicated phase5-polish-business-owner probes for mock OpenAI configuration, text polish, and batch polish behavior; the Python route shell and schema shell have been removed from the surviving Python API surface, the legacy ai_service compatibility shim has already been deleted, the route-facing AI_DENOISING prompt template definition/render path already lives in Rust PromptTemplateService plus bundled system_templates_data.json, the old Python generation-history runtime-store service file is physically deleted, and the remaining source map is now limited to the shared generation_history model file.",
            "rollback_files": []
        }
    })
}

impl PolishService {
    fn build_history_prompt(original_text: &str) -> String {
        let preview = original_text.chars().take(100).collect::<String>();
        format!("原文: {}...", preview)
    }

    async fn record_polish_history(
        db: &DatabaseConnection,
        project_id: i64,
        original_text: &str,
        polished_text: &str,
        model_name: Option<&str>,
    ) -> Result<(), String> {
        generation_history::ActiveModel {
            id: Set(Uuid::new_v4().to_string()),
            project_id: Set(project_id.to_string()),
            chapter_id: Set(None),
            prompt: Set(Some(Self::build_history_prompt(original_text))),
            generated_content: Set(Some(polished_text.to_string())),
            model: Set(Some(model_name.unwrap_or("default").to_string())),
            tokens_used: Set(None),
            generation_time: Set(None),
            created_at: Set(Some(Utc::now().naive_utc())),
        }
        .insert(db)
        .await
        .map_err(|error| format!("记录AI去味历史失败: {}", error))?;

        Ok(())
    }

    async fn polish_text(
        db: &DatabaseConnection,
        user_id: &str,
        project_id: Option<i64>,
        original_text: &str,
        options: PolishExecutionOptions<'_>,
    ) -> Result<Value, String> {
        let config = options.resolve_ai_config(db, user_id).await?;
        let candidate =
            generate_book_polish_candidate(options.generation_request(original_text), config)
                .await
                .map_err(|error| error.to_string())?;
        let polished_text = candidate.content;

        if let Some(project_id) = project_id {
            Self::record_polish_history(
                db,
                project_id,
                original_text,
                &polished_text,
                options.model_override,
            )
            .await?;
        }

        Ok(json!({
            "original_text": original_text,
            "polished_text": polished_text,
            "word_count_before": candidate.word_count_before,
            "word_count_after": candidate.word_count_after,
        }))
    }

    async fn polish_batch(
        db: &DatabaseConnection,
        user_id: &str,
        texts: &[String],
        options: PolishExecutionOptions<'_>,
    ) -> Result<Value, String> {
        let config = options.resolve_ai_config(db, user_id).await?;

        let mut results = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let candidate =
                generate_book_polish_candidate(options.generation_request(text), config.clone())
                    .await
                    .map_err(|error| error.to_string())?;

            results.push(json!({
                "index": index,
                "original": text,
                "polished": candidate.content,
                "word_count_before": candidate.word_count_before,
                "word_count_after": candidate.word_count_after,
            }));
        }

        Ok(json!({
            "total": results.len(),
            "results": results,
        }))
    }
}

fn default_focus_mode() -> String {
    "balanced".into()
}
fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
pub(crate) struct PolishRequest {
    #[serde(alias = "text")]
    original_text: String,
    project_id: Option<i64>,
    provider: Option<String>,
    model: Option<String>,
    temperature: Option<f64>,
    style: Option<String>,
    #[serde(default = "default_focus_mode")]
    focus_mode: String,
    #[serde(default = "default_true")]
    preserve_paragraphs: bool,
    #[serde(default = "default_true")]
    retain_hooks: bool,
}

#[derive(Deserialize)]
pub(crate) struct PolishBatchRequest {
    texts: Vec<String>,
    #[allow(dead_code)]
    project_id: Option<i64>,
    provider: Option<String>,
    model: Option<String>,
    temperature: Option<f64>,
    style: Option<String>,
    #[serde(default = "default_focus_mode")]
    focus_mode: String,
    #[serde(default = "default_true")]
    preserve_paragraphs: bool,
    #[serde(default = "default_true")]
    retain_hooks: bool,
}

pub(crate) async fn execute_polish_text_task(
    db: &DatabaseConnection,
    user_id: &str,
    body: PolishRequest,
) -> Result<Value, String> {
    let original = body.original_text.trim().to_string();
    if original.is_empty() {
        return Err("original_text 或 text 不能为空".to_string());
    }

    PolishService::polish_text(
        db,
        user_id,
        body.project_id,
        &original,
        PolishExecutionOptions::from_request(&body),
    )
    .await
    .map_err(|error| format!("AI去味失败: {}", error))
}

pub(crate) async fn execute_polish_batch_task(
    db: &DatabaseConnection,
    user_id: &str,
    body: PolishBatchRequest,
) -> Result<Value, String> {
    let normalized: Vec<String> = body
        .texts
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();

    if normalized.is_empty() {
        return Err("texts 不能为空".to_string());
    }

    PolishService::polish_batch(
        db,
        user_id,
        &normalized,
        PolishExecutionOptions::from_batch_request(&body),
    )
    .await
    .map_err(|error| format!("批量AI去味失败: {}", error))
}

async fn polish_text(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<PolishRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match execute_polish_text_task(&db, &claims.sub, body).await {
        Ok(data) => Ok(Json(data)),
        Err(e) => {
            let status = if e.contains("不能为空") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err((status, Json(json!({"detail": e}))))
        }
    }
}

async fn polish_batch(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<PolishBatchRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    match execute_polish_batch_task(&db, &claims.sub, body).await {
        Ok(data) => Ok(Json(data)),
        Err(e) => {
            let status = if e.contains("不能为空") {
                StatusCode::BAD_REQUEST
            } else {
                StatusCode::INTERNAL_SERVER_ERROR
            };
            Err((status, Json(json!({"detail": e}))))
        }
    }
}

pub fn routes() -> Router {
    Router::new()
        .route(POLISH_TEXT_ROUTE, post(polish_text))
        .route(POLISH_BATCH_ROUTE, post(polish_batch))
}

#[cfg(test)]
mod tests {
    use super::{
        build_polish_route_owner_contract, PolishBatchRequest, PolishExecutionOptions,
        PolishRequest, PolishService, POLISH_BATCH_ROUTE, POLISH_TEXT_ROUTE,
    };
    use serde_json::json;

    #[test]
    fn polish_execution_options_preserve_single_and_batch_request_controls() {
        let single = PolishRequest {
            original_text: "原文".to_string(),
            project_id: Some(7),
            provider: Some("openai".to_string()),
            model: Some("model-a".to_string()),
            temperature: Some(0.4),
            style: Some("简洁".to_string()),
            focus_mode: "dialogue".to_string(),
            preserve_paragraphs: false,
            retain_hooks: true,
        };
        let batch = PolishBatchRequest {
            texts: vec!["第一段".to_string()],
            project_id: Some(8),
            provider: None,
            model: Some("model-b".to_string()),
            temperature: None,
            style: None,
            focus_mode: "pacing".to_string(),
            preserve_paragraphs: true,
            retain_hooks: false,
        };

        assert_eq!(
            PolishExecutionOptions::from_request(&single),
            PolishExecutionOptions {
                style: Some("简洁"),
                focus_mode: "dialogue",
                preserve_paragraphs: false,
                retain_hooks: true,
                provider_override: Some("openai"),
                model_override: Some("model-a"),
                temperature_override: Some(0.4),
            }
        );
        assert_eq!(
            PolishExecutionOptions::from_batch_request(&batch),
            PolishExecutionOptions {
                style: None,
                focus_mode: "pacing",
                preserve_paragraphs: true,
                retain_hooks: false,
                provider_override: None,
                model_override: Some("model-b"),
                temperature_override: None,
            }
        );
    }

    #[test]
    fn should_publish_polish_route_owner_contract() {
        let contract = build_polish_route_owner_contract();

        assert_eq!(contract["owner"], json!("polish"));
        assert_eq!(
            contract["rust_owner"],
            json!("backend-rs/src/api/books/polish.rs")
        );
        assert_eq!(contract["routes"]["polish_text"], json!(POLISH_TEXT_ROUTE));
        assert_eq!(
            contract["routes"]["polish_batch"],
            json!(POLISH_BATCH_ROUTE)
        );
        assert_eq!(contract["methods"]["polish_text"], json!(["POST"]));
        assert_eq!(contract["methods"]["polish_batch"], json!(["POST"]));
        assert_eq!(contract["service_owners"].as_array().map(Vec::len), Some(6));
        assert_eq!(
            contract["readiness_probes"].as_array().map(Vec::len),
            Some(5)
        );
        assert_eq!(
            contract["readiness_probes"]
                .as_array()
                .and_then(|probes| probes.last()),
            Some(&json!("polish-batch-business-rust"))
        );
        assert_eq!(
            contract["source_map_files"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            contract["source_map_files"][0],
            json!("backend/migrator_app/models/generation_history.py")
        );
        assert_eq!(
            contract["owner_profile"]["name"],
            json!("phase5-polish-business-owner")
        );
        let business_probes = contract["owner_profile"]["business_probes"]
            .as_array()
            .expect("business probes should be present");
        assert_eq!(business_probes.len(), 3);
        assert!(business_probes
            .iter()
            .any(|probe| probe == "polish-text-business-rust"));
        assert_eq!(
            contract["owner_profile"]["python_fallback_probe_count"],
            json!(0)
        );
        assert_eq!(
            contract["business_smoke_status"]["status"],
            json!("covered_by_dedicated_rust_owner_profile")
        );
        assert_eq!(
            contract["business_smoke_status"]["readiness_probe_count"],
            json!(5)
        );
        assert_eq!(
            contract["business_smoke_status"]["business_probe_count"],
            json!(3)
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
            json!("explicit polish generation_history source-map freeze/delete/repoint approval with same-round rollback policy")
        );
        assert!(contract["migration_policy"]
            .as_str()
            .unwrap()
            .contains("phase5-polish-business-owner"));
        assert!(contract["migration_policy"]
            .as_str()
            .unwrap()
            .contains("PromptTemplateService"));
        assert!(contract["behavior_contract"]["project_history"]
            .as_str()
            .unwrap_or_default()
            .contains("generation_history"));
        assert_eq!(
            contract["rollback_boundary"]["source_map_freeze_candidate_ready"],
            json!(true)
        );
        assert_eq!(
            contract["rollback_boundary"]["full_module_freeze_ready"],
            json!(true)
        );
        assert_eq!(
            contract["rollback_boundary"]["python_bootstrap_status"],
            json!("polish_route_runtime_registration_deleted_no_python_route_shell_remains")
        );
        assert_eq!(
            contract["rollback_boundary"]["python_route_files_status"],
            json!("polish_route_source_map_deleted_remaining_generation_history_model_only")
        );
        assert_eq!(
            contract["rollback_boundary"]["python_fallback_removal_ready"],
            json!(true)
        );
        assert_eq!(
            contract["rollback_boundary"]["remaining_blockers"],
            json!([])
        );
        assert_eq!(contract["rollback_boundary"]["rollback_files"], json!([]));
    }

    #[test]
    fn should_keep_polish_route_group_paths_stable() {
        let contract = build_polish_route_owner_contract();

        assert_eq!(
            contract["routes"],
            json!({
                "polish_text": POLISH_TEXT_ROUTE,
                "polish_batch": POLISH_BATCH_ROUTE
            })
        );
    }

    #[test]
    fn should_build_python_compatible_polish_history_prompt() {
        let original = "一二三四五六七八九十".repeat(12);
        let prompt = PolishService::build_history_prompt(&original);

        assert!(prompt.starts_with("原文: "));
        assert!(prompt.ends_with("..."));
        assert_eq!(
            prompt
                .trim_start_matches("原文: ")
                .trim_end_matches("...")
                .chars()
                .count(),
            100
        );
    }
}
