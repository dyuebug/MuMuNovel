use std::collections::HashMap;

use axum::{extract::Extension, http::StatusCode, response::Json, routing::post, Router};
use sea_orm::DatabaseConnection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::ai::service::AIService;
use crate::services::auth::Claims;
use crate::services::prompt_template_service::PromptTemplateService;
use crate::services::settings_service::SettingsService;

const INSPIRATION_GENERATE_OPTIONS_ROUTE: &str = "/inspiration/generate-options";
const INSPIRATION_REFINE_OPTIONS_ROUTE: &str = "/inspiration/refine-options";
const INSPIRATION_QUICK_GENERATE_ROUTE: &str = "/inspiration/quick-generate";

struct InspirationService;

const TEMPERATURES: &[(&str, f64)] = &[
    ("title", 0.9),
    ("description", 0.78),
    ("theme", 0.72),
    ("genre", 0.62),
];

const MAX_RETRIES: u32 = 3;

const STYLE_GUARD_BASE: &str = r#"【创作原则】
- 以用户原始想法、明确偏好和已选信息为依据；用户明确改动优先于先前冲突的偏好。
- 风格服从用户想写的故事。只有用户要求商业爽文、强冲突或特定平台风格时才强化相应卖点；日常、温暖、慢热和克制的故事同样成立。
- 自然、具体地表达人物和处境，不强迫每项都有反转、倒计时、极端选择或统一句式。
- 候选之间提供有意义的差别，而非只替换同义词；差别不得以推翻已选事实为代价。
- 只输出当前任务的纯JSON结果，不输出流程说明、自我评价或Markdown。"#;

const STEP_EXTRA_GUARD: &[(&str, &str)] = &[
    ("title", "【书名】同一个故事可以有不同命名视角和语感，不要为六个书名编造六套新设定。避免批量套用同一句式。"),
    ("description", "【简介】在原始想法和已选书名范围内，探索不同的人物关系、生活处境或行动可能。用细节让故事可写，不要把不同开头误当作不同故事方向；不规定开场手法配额。"),
    ("theme", "【主题】从已选简介里发现不同但相容的关切、情感或问题，用普通人会说的话表达。不另起剧情，不套固定三拍或价值对撞公式。"),
    ("genre", "【类型】按已选内容准确归类，使用常见且可组合的标签；准确优先于求新，不能为了凑差异改变题材或添加不存在的元素。"),
];

#[cfg(test)]
fn build_inspiration_route_owner_contract() -> Value {
    json!({
        "owner": "inspiration",
        "rust_owner": "backend-rs/src/api/inspiration.rs",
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
            "backend-rs/src/api/inspiration.rs",
            "backend-rs/src/services/prompt_template_service.rs",
            "backend-rs/src/services/settings_service.rs",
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

impl InspirationService {
    fn normalize_research_text(value: impl AsRef<str>, limit: usize) -> String {
        let text = value
            .as_ref()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if text.chars().count() <= limit {
            return text;
        }
        text.chars()
            .take(limit.saturating_sub(3))
            .collect::<String>()
            + "..."
    }

    fn compose_research_query(
        step: &str,
        context: &Value,
        feedback: Option<&str>,
        custom_query: Option<&str>,
    ) -> String {
        let custom_query = custom_query.unwrap_or("").trim();
        if !custom_query.is_empty() {
            return Self::normalize_research_text(custom_query, 320);
        }

        let step_label = match step {
            "title" => "小说书名创意",
            "description" => "小说简介与冲突设计",
            "theme" => "小说主题与价值冲突",
            "genre" => "小说类型定位与读者偏好",
            _ => step,
        };

        let mut parts = vec![step_label.to_string()];
        for key in ["initial_idea", "title", "description", "theme"] {
            if let Some(value) = context.get(key).and_then(|value| value.as_str()) {
                let text = Self::normalize_research_text(value, 140);
                if !text.is_empty() {
                    parts.push(text);
                }
            }
        }
        if let Some(feedback) = feedback {
            let text = Self::normalize_research_text(feedback, 100);
            if !text.is_empty() {
                parts.push(text);
            }
        }
        Self::normalize_research_text(parts.join(" | "), 320)
    }

    fn build_research_payload(query: &str, enabled: bool) -> Value {
        if !enabled || query.trim().is_empty() {
            return json!({});
        }
        json!({
            "research_query": query,
            "research_assets": [],
            "research_status": "not_performed"
        })
    }

    fn attach_research_payload(mut result: Value, query: &str, enabled: bool) -> Value {
        let research_payload = Self::build_research_payload(query, enabled);
        let Some(map) = result.as_object_mut() else {
            return result;
        };
        if let Some(research_query) = research_payload.get("research_query") {
            map.insert("research_query".to_string(), research_query.clone());
        }
        if let Some(research_assets) = research_payload.get("research_assets") {
            map.insert("research_assets".to_string(), research_assets.clone());
        }
        map.insert(
            "research_status".to_string(),
            json!(if enabled {
                "not_performed"
            } else {
                "not_requested"
            }),
        );
        result
    }

    fn step_temperature(step: &str) -> f64 {
        TEMPERATURES
            .iter()
            .find(|(candidate, _)| *candidate == step)
            .map(|(_, temperature)| *temperature)
            .unwrap_or(0.7)
    }

    fn template_keys(step: &str) -> Option<(&'static str, &'static str)> {
        match step {
            "title" => Some(("INSPIRATION_TITLE_SYSTEM", "INSPIRATION_TITLE_USER")),
            "description" => Some((
                "INSPIRATION_DESCRIPTION_SYSTEM",
                "INSPIRATION_DESCRIPTION_USER",
            )),
            "theme" => Some(("INSPIRATION_THEME_SYSTEM", "INSPIRATION_THEME_USER")),
            "genre" => Some(("INSPIRATION_GENRE_SYSTEM", "INSPIRATION_GENRE_USER")),
            _ => None,
        }
    }

    fn build_style_guard(step: &str) -> String {
        let extra = STEP_EXTRA_GUARD
            .iter()
            .find(|(candidate, _)| *candidate == step)
            .map(|(_, text)| *text)
            .unwrap_or("");
        format!("{}\n{}", STYLE_GUARD_BASE, extra)
    }

    fn clean_json_response(content: &str) -> String {
        let trimmed = content.trim();

        if let Some(inner) = trimmed
            .strip_prefix("```json")
            .and_then(|value| value.strip_suffix("```"))
            .or_else(|| {
                trimmed
                    .strip_prefix("```")
                    .and_then(|value| value.strip_suffix("```"))
            })
        {
            return inner.trim().to_string();
        }

        if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
            let extracted = &trimmed[start..=end];
            if extracted.len() > trimmed.len() / 3 {
                return extracted.to_string();
            }
        }

        trimmed.to_string()
    }

    fn validate_options(step: &str, result: &Value) -> Result<(), String> {
        let options = result
            .get("options")
            .and_then(|options| options.as_array())
            .ok_or("缺少options字段或不是数组")?;

        if options.len() < 3 {
            return Err(format!(
                "选项数量不足，至少需要3个，当前只有{}个",
                options.len()
            ));
        }
        if options.len() > 10 {
            return Err(format!("选项数量过多，最多10个，当前有{}个", options.len()));
        }

        let mut seen: Vec<String> = Vec::new();
        for (index, option) in options.iter().enumerate() {
            let text = option.as_str().unwrap_or("");
            if text.trim().is_empty() {
                return Err(format!("第{}个选项为空", index + 1));
            }
            if text.chars().count() > 500 {
                return Err(format!("第{}个选项过长（超过500字符）", index + 1));
            }
            if step == "genre" && text.chars().count() > 10 {
                return Err(format!("类型标签【{}】过长，应该在2-10字之间", text));
            }

            let normalized: String = text
                .trim()
                .to_lowercase()
                .chars()
                .filter(|character| character.is_alphanumeric())
                .collect();
            if seen.contains(&normalized) {
                return Err("选项存在重复或近似重复，请提升差异度".to_string());
            }
            seen.push(normalized);
        }

        if step == "description" || step == "theme" {
            let min_len = if step == "description" { 50 } else { 35 };
            for (index, option) in options.iter().enumerate() {
                let text = option.as_str().unwrap_or("");
                if text.trim().chars().count() < min_len {
                    return Err(format!("第{}个选项过短，信息密度不足", index + 1));
                }
            }
        }

        Ok(())
    }

    fn build_format_params(context: &Value) -> HashMap<String, String> {
        let mut params = HashMap::new();
        let empty = String::new();

        let initial_idea = context
            .get("initial_idea")
            .and_then(|value| value.as_str())
            .or_else(|| context.get("description").and_then(|value| value.as_str()))
            .unwrap_or("");
        params.insert("initial_idea".to_string(), initial_idea.to_string());
        params.insert(
            "title".to_string(),
            context
                .get("title")
                .and_then(|value| value.as_str())
                .unwrap_or(&empty)
                .to_string(),
        );
        params.insert(
            "description".to_string(),
            context
                .get("description")
                .and_then(|value| value.as_str())
                .unwrap_or(&empty)
                .to_string(),
        );
        params.insert(
            "theme".to_string(),
            context
                .get("theme")
                .and_then(|value| value.as_str())
                .unwrap_or(&empty)
                .to_string(),
        );
        params
    }

    fn bounded_context_items(
        context: &Value,
        key: &str,
        count: usize,
        limit: usize,
    ) -> Vec<String> {
        context
            .get(key)
            .and_then(Value::as_array)
            .map(|items| {
                let mut bounded: Vec<_> = items
                    .iter()
                    .rev()
                    .filter_map(Value::as_str)
                    .map(|text| text.trim().chars().take(limit).collect::<String>())
                    .filter(|text| !text.is_empty())
                    .take(count)
                    .collect();
                bounded.reverse();
                bounded
            })
            .unwrap_or_default()
    }

    fn session_prompt(context: &Value, step: &str) -> String {
        let preferences = Self::bounded_context_items(context, "preferences", 12, 1000);
        let recent = Self::bounded_context_items(context, "recent_options", 18, 500);
        format!(
            "\n\n【用户反馈记录，按先后顺序】\n{}\n\
             最新明确修改覆盖较早的冲突偏好；只针对书名长度、句式等局部表达的反馈不要扩展成全书限制。\n\
             【本步骤最近展示的候选】\n{}\n\
             展示记录不是厌恶清单；未选中不代表不喜欢。{}",
            json!(preferences), json!(recent),
            if step == "genre" {
                "类型仍以准确为主，允许重复确实适合的标签。"
            } else {
                "新一批应探索尚未展示的切入点；若用户只要求换表达，就保留故事方向。"
            }
        )
    }

    fn attach_session_context(mut result: Value, context: &Value) -> Value {
        let mut session = json!(Self::build_format_params(context));
        session["preferences"] = json!(Self::bounded_context_items(
            context,
            "preferences",
            12,
            1000
        ));
        if let Some(map) = result.as_object_mut() {
            map.insert("session_context".to_string(), session);
        }
        result
    }

    fn build_option_prompts(
        step: &str,
        context: &Value,
        feedback: Option<&str>,
        previous_options: &[String],
    ) -> Result<(String, String), String> {
        let (system_key, user_key) =
            Self::template_keys(step).ok_or(format!("不支持的步骤: {}", step))?;
        let system = PromptTemplateService::system_template_info(system_key)
            .ok_or(format!("模板 {} 不存在", system_key))?;
        let user = PromptTemplateService::system_template_info(user_key)
            .ok_or(format!("模板 {} 不存在", user_key))?;
        let params = Self::build_format_params(context);
        let system_prompt = format!(
            "{}\n\n{}",
            PromptTemplateService::format_prompt_once(&system.content, &params),
            Self::build_style_guard(step)
        );
        let mut user_prompt = PromptTemplateService::format_prompt_once(&user.content, &params);
        user_prompt.push_str(&format!(
            "\n\n【已有创作信息，除非用户明确修改，否则保留】\n{}",
            json!(params)
        ));
        user_prompt.push_str(&Self::session_prompt(context, step));
        if let Some(feedback) = feedback {
            let previous = json!({ "previous_options": previous_options });
            let previous = Self::bounded_context_items(&previous, "previous_options", 18, 500);
            user_prompt.push_str(&format!(
                "\n\n【本轮明确反馈】\n{}\n【上一轮候选】\n{}\n\
                 按反馈意图调整：换表达不等于换故事，要求换方向时再探索不同故事可能。\n\
                 保留已确定信息和仍然有效的偏好，只返回当前步骤候选JSON。",
                feedback.trim().chars().take(1000).collect::<String>(),
                json!(previous)
            ));
        }
        Ok((system_prompt, user_prompt))
    }

    fn repair_prompt(user_prompt: &str, error: &str, content: &str) -> String {
        format!(
            "{}\n\n【格式修复，不是重新构思】\n校验失败：{}\n上一批响应（可能截断）：\n{}\n\
             保留其中合法、互不重复且符合用户意图的候选，只修复JSON结构、无效项或重复项。\n\
             options必须为3到10个有效字符串，优先返回6项。只返回修复后的纯JSON。",
            user_prompt,
            error,
            content.chars().take(8000).collect::<String>()
        )
    }

    async fn generate_options_with<F, Fut>(
        step: &str,
        system_prompt: &str,
        user_prompt: &str,
        mut generate: F,
    ) -> Result<Value, String>
    where
        F: FnMut(String, String) -> Fut,
        Fut: std::future::Future<Output = Result<String, String>>,
    {
        let mut prompt = user_prompt.to_string();
        let mut last_error = String::new();
        for _ in 0..MAX_RETRIES {
            let content = generate(system_prompt.to_string(), prompt).await?;
            let parsed = serde_json::from_str::<Value>(&Self::clean_json_response(&content))
                .map_err(|error| format!("JSON解析失败: {}", error));
            let validated = parsed.and_then(|result| {
                Self::validate_options(step, &result)?;
                Ok(result)
            });
            match validated {
                Ok(result) => return Ok(result),
                Err(error) => {
                    prompt = Self::repair_prompt(user_prompt, &error, &content);
                    last_error = error;
                }
            }
        }
        Ok(json!({
            "prompt": format!("请为【{}】提供内容：", step),
            "options": ["让AI重新生成", "我自己输入"],
            "error": format!("AI生成格式错误（{}），已尝试{}次，请手动重试或自己输入", last_error, MAX_RETRIES)
        }))
    }

    async fn call_ai_for_json(
        db: &DatabaseConnection,
        user_id: &str,
        system_prompt: &str,
        user_prompt: &str,
        temperature: f64,
    ) -> Result<String, String> {
        let config =
            SettingsService::build_ai_config(db, user_id, None, None, Some(temperature)).await?;
        let service = AIService::new(config);

        use futures::StreamExt;

        let rx = service.generate_text_stream(
            user_prompt.to_string(),
            Some(system_prompt.to_string()),
            None,
        );
        let mut accumulated = String::new();
        tokio::pin!(rx);
        while let Some(chunk) = rx.next().await {
            match chunk {
                Ok(chunk) => {
                    if let Some(text) = chunk.content {
                        accumulated.push_str(&text);
                    }
                }
                Err(error) => return Err(error),
            }
        }

        Ok(accumulated)
    }

    async fn generate_options(
        db: &DatabaseConnection,
        user_id: &str,
        step: &str,
        context: &Value,
        enable_web_research: bool,
        web_research_query: Option<&str>,
    ) -> Result<Value, String> {
        Self::generate_option_batch(
            db,
            user_id,
            step,
            context,
            None,
            &[],
            enable_web_research,
            web_research_query,
        )
        .await
    }

    async fn refine_options(
        db: &DatabaseConnection,
        user_id: &str,
        request: &RefineOptionsRequest,
    ) -> Result<Value, String> {
        Self::generate_option_batch(
            db,
            user_id,
            &request.step,
            &request.context,
            Some(&request.feedback),
            &request.previous_options,
            request.enable_web_research.unwrap_or(false),
            request.web_research_query.as_deref(),
        )
        .await
    }

    async fn generate_option_batch(
        db: &DatabaseConnection,
        user_id: &str,
        step: &str,
        context: &Value,
        feedback: Option<&str>,
        previous_options: &[String],
        enable_web_research: bool,
        web_research_query: Option<&str>,
    ) -> Result<Value, String> {
        let (system_prompt, user_prompt) =
            Self::build_option_prompts(step, context, feedback, previous_options)?;
        let research_query =
            Self::compose_research_query(step, context, feedback, web_research_query);
        let temperature = Self::step_temperature(step);
        let generated = Self::generate_options_with(
            step,
            &system_prompt,
            &user_prompt,
            |system, user| async move {
                Self::call_ai_for_json(db, user_id, &system, &user, temperature).await
            },
        )
        .await;
        let result = match generated {
            Ok(result) => Ok(Self::attach_research_payload(
                result,
                &research_query,
                enable_web_research,
            )),
            Err(error) if Self::is_temporary_ai_gateway_error(&error) => {
                Ok(Self::temporary_ai_unavailable_options_response(
                    step,
                    &research_query,
                    enable_web_research,
                    &error,
                ))
            }
            Err(error) => Err(format!("AI调用失败: {}", error)),
        }?;
        Ok(Self::attach_session_context(result, context))
    }

    async fn quick_generate(
        db: &DatabaseConnection,
        user_id: &str,
        title: Option<&str>,
        description: Option<&str>,
        theme: Option<&str>,
        genre: Option<&[String]>,
        narrative_perspective: Option<&str>,
        context: &Value,
    ) -> Result<Value, String> {
        let template = PromptTemplateService::system_template_info("INSPIRATION_QUICK_COMPLETE")
            .ok_or("INSPIRATION_QUICK_COMPLETE 模板不存在")?;

        let mut existing_parts: Vec<String> = Vec::new();
        if let Some(title) = title {
            if !title.is_empty() {
                existing_parts.push(format!("- 书名：{}", title));
            }
        }
        if let Some(description) = description {
            if !description.is_empty() {
                existing_parts.push(format!("- 简介：{}", description));
            }
        }
        if let Some(theme) = theme {
            if !theme.is_empty() {
                existing_parts.push(format!("- 主题：{}", theme));
            }
        }
        if let Some(genre) = genre {
            if !genre.is_empty() {
                existing_parts.push(format!("- 类型：{}", genre.join(", ")));
            }
        }
        if let Some(perspective) = narrative_perspective {
            if !perspective.is_empty() {
                existing_parts.push(format!("- 叙事视角：{}", perspective));
            }
        }
        let existing_text = if existing_parts.is_empty() {
            "暂无信息".to_string()
        } else {
            existing_parts.join("\n")
        };

        let mut format_params: HashMap<String, String> = HashMap::new();
        format_params.insert("existing".to_string(), existing_text);
        let mut system_prompt =
            PromptTemplateService::format_prompt_once(&template.content, &format_params);

        system_prompt.push_str(&format!(
            "\n\n{}\n【智能补全专项】保证四个字段像同一部小说，人物语气自然，信息前后一致；\
             仅返回JSON字段值，不输出流程说明或执行步骤；\
             保留用户要求的风格和已有事实，不强行升级冲突；\
             如果用户没给叙事视角，请补一个适合当前故事的视角。",
            Self::build_style_guard("description")
        ));
        system_prompt.push_str(&Self::session_prompt(context, "description"));
        if let Some(idea) = context.get("initial_idea").and_then(Value::as_str) {
            system_prompt.push_str(&format!("\n原始灵感：{}", idea));
        }

        let user_prompt = "请在不偏离现有信息的前提下补全缺失字段，只返回JSON。";
        let temperature = 0.78;

        let content = Self::call_ai_for_json(db, user_id, &system_prompt, user_prompt, temperature)
            .await
            .map_err(|error| format!("AI调用失败: {}", error))?;

        let cleaned = Self::clean_json_response(&content);
        let result: Value =
            serde_json::from_str(&cleaned).map_err(|error| format!("JSON解析失败: {}", error))?;

        let result_genre = Self::normalize_genre_list(result.get("genre"));
        let result_perspective = result
            .get("narrative_perspective")
            .and_then(|value| value.as_str())
            .unwrap_or("第三人称");

        let final_genre: Vec<String> = match genre {
            Some(genre) if !genre.is_empty() => genre.to_vec(),
            _ => result_genre,
        };

        Ok(Self::attach_session_context(
            json!({
                "title": title.filter(|value| !value.trim().is_empty()).unwrap_or_else(|| result.get("title").and_then(|value| value.as_str()).unwrap_or("")),
                "description": description.filter(|value| !value.trim().is_empty()).unwrap_or_else(|| result.get("description").and_then(|value| value.as_str()).unwrap_or("")),
                "theme": theme.filter(|value| !value.trim().is_empty()).unwrap_or_else(|| result.get("theme").and_then(|value| value.as_str()).unwrap_or("")),
                "genre": final_genre,
                "narrative_perspective": narrative_perspective
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or(result_perspective),
            }),
            context,
        ))
    }

    fn normalize_genre_list(value: Option<&Value>) -> Vec<String> {
        let Some(value) = value else {
            return vec![];
        };

        let mut items: Vec<String> = Vec::new();
        if let Some(array) = value.as_array() {
            for item in array {
                if let Some(text) = item.as_str() {
                    for part in text.split(|character: char| {
                        character == '，'
                            || character == ','
                            || character == '、'
                            || character == '/'
                            || character == '|'
                            || character == '｜'
                    }) {
                        let trimmed = part.trim();
                        if !trimmed.is_empty() {
                            items.push(trimmed.to_string());
                        }
                    }
                }
            }
        } else if let Some(text) = value.as_str() {
            for part in text.split(|character: char| {
                character == '，'
                    || character == ','
                    || character == '、'
                    || character == '/'
                    || character == '|'
                    || character == '｜'
            }) {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    items.push(trimmed.to_string());
                }
            }
        }

        let mut seen = std::collections::HashSet::new();
        items.retain(|item| seen.insert(item.clone()));
        items
    }

    fn is_temporary_ai_gateway_error(error: &str) -> bool {
        let lower = error.to_lowercase();
        lower.contains("openai stream http 502")
            || lower.contains("openai http 502")
            || lower.contains("http 502")
            || lower.contains("http 503")
            || lower.contains("http 504")
            || lower.contains("bad gateway")
            || lower.contains("service unavailable")
            || lower.contains("gateway timeout")
    }

    fn temporary_ai_unavailable_options_response(
        step: &str,
        research_query: &str,
        enable_web_research: bool,
        error: &str,
    ) -> Value {
        let manual_option = match step {
            "title" => "我自己输入书名",
            "description" => "我自己输入简介",
            "theme" => "我自己输入主题",
            "genre" => "我自己输入类型",
            _ => "我自己输入",
        };

        json!({
            "prompt": format!("请为【{}】提供内容：", step),
            "options": ["重新生成", manual_option, "暂时关闭联网搜索后再试"],
            "error": format!(
                "AI上游服务暂时不可用，已保留本次灵感上下文。你可以稍后重新生成，或先手动输入继续创作。（原始错误：{}）",
                error
            ),
            "research_query": if enable_web_research { research_query } else { "" },
            "research_assets": [],
            "research_status": if enable_web_research { "not_performed" } else { "not_requested" }
        })
    }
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

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum GenreInput {
    Single(String),
    Multiple(Vec<String>),
}

impl GenreInput {
    fn as_vec(&self) -> Vec<String> {
        match self {
            Self::Single(value) => vec![value.clone()],
            Self::Multiple(values) => values.clone(),
        }
    }
}

#[derive(Deserialize, Serialize)]
struct GenerateOptionsRequest {
    step: String,
    context: Value,
    enable_web_research: Option<bool>,
    web_research_query: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct RefineOptionsRequest {
    step: String,
    context: Value,
    feedback: String,
    #[serde(default)]
    previous_options: Vec<String>,
    enable_web_research: Option<bool>,
    web_research_query: Option<String>,
}

#[derive(Deserialize, Serialize)]
struct QuickGenerateRequest {
    title: Option<String>,
    description: Option<String>,
    theme: Option<String>,
    genre: Option<GenreInput>,
    narrative_perspective: Option<String>,
    #[serde(default)]
    context: Value,
}

pub(crate) async fn execute_generate_options_task(
    db: &DatabaseConnection,
    user_id: &str,
    payload: Value,
) -> Result<Value, String> {
    let body = serde_json::from_value::<GenerateOptionsRequest>(payload)
        .map_err(|error| format!("无效的灵感选项任务参数: {}", error))?;

    InspirationService::generate_options(
        db,
        user_id,
        &body.step,
        &body.context,
        body.enable_web_research.unwrap_or(false),
        body.web_research_query.as_deref(),
    )
    .await
}

pub(crate) async fn execute_refine_options_task(
    db: &DatabaseConnection,
    user_id: &str,
    payload: Value,
) -> Result<Value, String> {
    let body = serde_json::from_value::<RefineOptionsRequest>(payload)
        .map_err(|error| format!("无效的灵感优化任务参数: {}", error))?;

    InspirationService::refine_options(db, user_id, &body).await
}

pub(crate) async fn execute_quick_generate_task(
    db: &DatabaseConnection,
    user_id: &str,
    payload: Value,
) -> Result<Value, String> {
    let body = serde_json::from_value::<QuickGenerateRequest>(payload)
        .map_err(|error| format!("无效的灵感补全任务参数: {}", error))?;
    let normalized_genre = body.genre.as_ref().map(GenreInput::as_vec);
    let genre_ref: Option<&[String]> = normalized_genre.as_deref();

    InspirationService::quick_generate(
        db,
        user_id,
        body.title.as_deref(),
        body.description.as_deref(),
        body.theme.as_deref(),
        genre_ref,
        body.narrative_perspective.as_deref(),
        &body.context,
    )
    .await
}

async fn generate_options(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<GenerateOptionsRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let payload = serde_json::to_value(body).unwrap_or_else(|_| json!({}));
    match execute_generate_options_task(&db, &claims.sub, payload).await {
        Ok(data) => Ok(Json(data)),
        Err(e) => {
            let detail = format!("生成选项失败: {}", e);
            Err((
                inspiration_error_status(&detail),
                Json(json!({ "detail": detail })),
            ))
        }
    }
}

async fn refine_options(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<RefineOptionsRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let payload = serde_json::to_value(body).unwrap_or_else(|_| json!({}));
    match execute_refine_options_task(&db, &claims.sub, payload).await {
        Ok(data) => Ok(Json(data)),
        Err(e) => {
            let detail = format!("生成选项失败: {}", e);
            Err((
                inspiration_error_status(&detail),
                Json(json!({ "detail": detail })),
            ))
        }
    }
}

async fn quick_generate(
    Extension(db): Extension<DatabaseConnection>,
    Extension(claims): Extension<Claims>,
    Json(body): Json<QuickGenerateRequest>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let payload = serde_json::to_value(body).unwrap_or_else(|_| json!({}));
    match execute_quick_generate_task(&db, &claims.sub, payload).await {
        Ok(data) => Ok(Json(data)),
        Err(e) => {
            let detail = format!("智能补全失败: {}", e);
            Err((
                inspiration_error_status(&detail),
                Json(json!({ "detail": detail })),
            ))
        }
    }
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
        build_inspiration_route_owner_contract, inspiration_error_status, InspirationService,
        RefineOptionsRequest, INSPIRATION_GENERATE_OPTIONS_ROUTE, INSPIRATION_QUICK_GENERATE_ROUTE,
        INSPIRATION_REFINE_OPTIONS_ROUTE,
    };

    #[test]
    fn should_deserialize_refine_options_request_with_default_previous_options() {
        let request: RefineOptionsRequest = serde_json::from_value(json!({
            "step": "title",
            "context": {"theme": "成长"},
            "feedback": "更克制一些",
            "enable_web_research": true,
            "web_research_query": "克制风格书名"
        }))
        .expect("refine options request should deserialize");

        assert!(request.previous_options.is_empty());
        assert_eq!(request.enable_web_research, Some(true));
        assert_eq!(request.web_research_query.as_deref(), Some("克制风格书名"));
    }

    #[test]
    fn should_publish_inspiration_route_owner_contract() {
        let contract = build_inspiration_route_owner_contract();

        assert_eq!(contract["owner"], "inspiration");
        assert_eq!(contract["rust_owner"], "backend-rs/src/api/inspiration.rs");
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

    #[test]
    fn should_classify_openai_stream_gateway_errors_as_temporary() {
        assert!(InspirationService::is_temporary_ai_gateway_error(
            "OpenAI stream HTTP 502 Bad Gateway: error code: 502"
        ));
        assert!(InspirationService::is_temporary_ai_gateway_error(
            "OpenAI HTTP 503: service unavailable"
        ));
        assert!(InspirationService::is_temporary_ai_gateway_error(
            "OpenAI stream HTTP 504 Gateway Timeout"
        ));
        assert!(!InspirationService::is_temporary_ai_gateway_error(
            "api key missing"
        ));
        assert!(!InspirationService::is_temporary_ai_gateway_error(
            "OpenAI HTTP 401: unauthorized"
        ));
    }

    #[test]
    fn should_build_temporary_ai_unavailable_options_response_with_research_context() {
        let response = InspirationService::temporary_ai_unavailable_options_response(
            "title",
            "小说书名创意 | 我穿越到了18岁",
            true,
            "OpenAI stream HTTP 502 Bad Gateway: error code: 502",
        );

        assert_eq!(
            response["research_query"],
            json!("小说书名创意 | 我穿越到了18岁")
        );
        assert_eq!(response["research_assets"], json!([]));
        assert!(response["error"]
            .as_str()
            .expect("error")
            .contains("AI上游服务暂时不可用"));
        assert_eq!(
            response["options"],
            json!(["重新生成", "我自己输入书名", "暂时关闭联网搜索后再试"])
        );
    }

    #[test]
    fn should_keep_research_query_empty_when_web_research_disabled_for_temporary_fallback() {
        let response = InspirationService::temporary_ai_unavailable_options_response(
            "description",
            "小说简介与冲突设计 | 前世被诬陷",
            false,
            "OpenAI stream HTTP 502 Bad Gateway",
        );

        assert_eq!(response["research_query"], json!(""));
        assert_eq!(
            response["options"],
            json!(["重新生成", "我自己输入简介", "暂时关闭联网搜索后再试"])
        );
    }

    #[test]
    fn should_clean_json_markdown_fence() {
        let input = "```json\n{\"options\": [\"a\", \"b\", \"c\"]}\n```";
        let result = InspirationService::clean_json_response(input);
        assert_eq!(result, "{\"options\": [\"a\", \"b\", \"c\"]}");
    }

    #[test]
    fn should_keep_raw_json_response_when_already_clean() {
        let input = "  {\"options\": [\"a\", \"b\", \"c\"]}  ";
        let result = InspirationService::clean_json_response(input);
        assert!(result.contains("\"options\""));
    }

    #[test]
    fn should_validate_title_options_payload() {
        let result = json!({
            "options": ["选项一", "选项二", "选项三", "选项四", "选项五", "选项六"]
        });
        assert!(InspirationService::validate_options("title", &result).is_ok());
    }

    #[test]
    fn should_reject_too_few_options() {
        let result = json!({
            "options": ["a", "b"]
        });
        assert!(InspirationService::validate_options("title", &result).is_err());
    }

    #[test]
    fn inspiration_prompts_render_both_roles_for_every_step_and_refinement() {
        let context = json!({
            "initial_idea": "小镇夜班面包师",
            "title": "凌晨四点的面包",
            "description": "一对相处笨拙的邻居在夜班里慢慢熟悉",
            "theme": "允许普通人慢慢生活",
            "preferences": ["不要阴谋，不要拯救世界", "想要小人物生活感"],
            "recent_options": ["昨天的面包房"]
        });
        for step in ["title", "description", "theme", "genre"] {
            for feedback in [None, Some("只换表达，不换故事")] {
                let (system, user) = InspirationService::build_option_prompts(
                    step,
                    &context,
                    feedback,
                    &["旧候选".to_string()],
                )
                .unwrap();
                assert!(system.contains("小镇夜班面包师"));
                assert!(user.contains("小镇夜班面包师"));
                for key in ["initial_idea", "title", "description", "theme"] {
                    assert!(!system.contains(&format!("{{{}}}", key)));
                    assert!(!user.contains(&format!("{{{}}}", key)));
                }
                assert!(user.contains("不要阴谋，不要拯救世界"));
                assert!(user.contains("想要小人物生活感"));
                assert!(user.contains("昨天的面包房"));
                assert!(user.contains("展示记录不是厌恶清单"));
                if feedback.is_some() {
                    assert!(user.contains("只换表达，不换故事"));
                    assert!(user.contains("旧候选"));
                }
                assert!(!system.contains("至少两个选项"));
                assert!(!system.contains("至少覆盖"));
                assert!(!system.contains("至少命中其一"));
            }
        }
    }

    #[test]
    fn inspiration_formatter_does_not_render_user_values_recursively() {
        use crate::services::prompt_template_service::PromptTemplateService;
        use std::collections::HashMap;
        let params = HashMap::from([
            (
                "initial_idea".to_string(),
                "想写字面量{title}和{theme}".to_string(),
            ),
            ("title".to_string(), "不应替换进灵感".to_string()),
            ("theme".to_string(), String::new()),
        ]);
        let rendered = PromptTemplateService::format_prompt_once(
            r#"灵感：{initial_idea} 书名：{title} 主题：{theme} 未知：{unknown} JSON：{"options":[]} escaped：{{}}"#,
            &params,
        );
        assert_eq!(
            rendered,
            r#"灵感：想写字面量{title}和{theme} 书名：不应替换进灵感 主题： 未知：{unknown} JSON：{"options":[]} escaped：{{}}"#
        );
        let (system, _) =
            InspirationService::build_option_prompts("title", &json!({}), None, &[]).unwrap();
        assert!(!system.contains("{initial_idea}"));
    }

    #[test]
    fn inspiration_feedback_and_history_are_bounded_and_ordered() {
        let preferences: Vec<_> = (0..20).map(|n| format!("偏好{n}")).collect();
        let context = json!({ "preferences": preferences, "recent_options": ["旧方向", "新方向"] });
        let bounded = InspirationService::bounded_context_items(&context, "preferences", 12, 1000);
        assert_eq!(bounded.len(), 12);
        assert_eq!(bounded[0], "偏好8");
        assert_eq!(bounded[11], "偏好19");
        let oversized = json!({ "preferences": [null, 1, "", "人".repeat(2000)] });
        assert_eq!(
            InspirationService::bounded_context_items(&oversized, "preferences", 12, 1000)[0]
                .chars()
                .count(),
            1000
        );
        let prompt = InspirationService::session_prompt(&context, "genre");
        assert!(prompt.contains("准确为主"));
        assert!(prompt.contains("最新明确修改覆盖"));
        assert!(
            InspirationService::bounded_context_items(&json!({}), "preferences", 12, 1000)
                .is_empty()
        );
    }

    #[test]
    fn inspiration_template_hashes_and_sync_rules_match_new_contents() {
        use crate::services::prompt_template_service::PromptTemplateService;
        for template in PromptTemplateService::all_system_templates()
            .iter()
            .filter(|template| template.template_key.starts_with("INSPIRATION_"))
        {
            assert_eq!(
                template.content_hash,
                PromptTemplateService::calculate_content_hash(&template.content)
            );
            let rule = PromptTemplateService::sync_rule(&template.template_key).unwrap();
            assert!(rule.current_hashes.contains(&template.content_hash));
            assert!(!rule.legacy_hashes.contains(&template.content_hash));
            assert!(template.content.contains("rule_v3_fusion_20260303"));
            assert!(!template.content.contains("至少2个"));
            assert!(!template.content.contains("命题→冲突"));
        }
    }

    #[tokio::test]
    async fn inspiration_repairs_parse_then_duplicate_errors_with_specific_feedback() {
        use std::future::ready;
        let (system, user) = InspirationService::build_option_prompts(
            "title",
            &json!({"initial_idea": "普通人的面包店"}),
            None,
            &[],
        )
        .unwrap();
        let mut responses = vec![
            "not valid json".to_string(),
            json!({"options": ["保留的面包店", "保留的面包店", "保留的夜班"]}).to_string(),
            json!({"options": ["保留的面包店", "新的街角", "保留的夜班"]}).to_string(),
        ]
        .into_iter();
        let mut captured = Vec::new();
        let result =
            InspirationService::generate_options_with("title", &system, &user, |system, user| {
                captured.push((system, user));
                ready(Ok(responses.next().unwrap()))
            })
            .await
            .unwrap();
        assert_eq!(captured.len(), 3);
        assert_eq!(captured[0].0, system);
        assert!(captured[1].1.contains("JSON解析失败"));
        assert!(captured[2].1.contains("重复"));
        assert!(captured[2].1.contains("保留的面包店"));
        assert!(captured[2].1.contains("只修复JSON结构"));
        assert!(captured[2].1.contains("普通人的面包店"));
        assert_eq!(result["options"][0], "保留的面包店");
    }

    #[tokio::test]
    async fn inspiration_accepts_valid_first_response_without_extra_calls() {
        let mut calls = 0;
        let expected = json!({"options": ["甲", "乙", "丙"]});
        let result =
            InspirationService::generate_options_with("title", "system", "user", |_, _| {
                calls += 1;
                std::future::ready(Ok(expected.to_string()))
            })
            .await
            .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(result, expected);
    }

    #[tokio::test]
    async fn inspiration_stops_after_budget_and_propagates_auth_errors_without_retry() {
        let mut calls = 0;
        let result =
            InspirationService::generate_options_with("title", "system", "user", |_, _| {
                calls += 1;
                std::future::ready(Ok("broken".to_string()))
            })
            .await
            .unwrap();
        assert_eq!(calls, 3);
        assert!(result["error"].as_str().unwrap().contains("JSON解析失败"));
        let mut auth_calls = 0;
        let error = InspirationService::generate_options_with("title", "system", "user", |_, _| {
            auth_calls += 1;
            std::future::ready(Err("OpenAI HTTP 401: unauthorized".to_string()))
        })
        .await
        .unwrap_err();
        assert_eq!(auth_calls, 1);
        assert_eq!(inspiration_error_status(&error), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn inspiration_recovery_context_retains_preferences_and_selected_facts() {
        let result = InspirationService::attach_session_context(
            json!({"options":["甲","乙","丙"]}),
            &json!({"initial_idea":"小人物生活", "title":"夜班", "preferences":["不要阴谋"]}),
        );
        assert_eq!(result["session_context"]["title"], "夜班");
        assert_eq!(result["session_context"]["initial_idea"], "小人物生活");
        assert_eq!(result["session_context"]["preferences"][0], "不要阴谋");
        let query_only = InspirationService::attach_research_payload(result, "生活资料", true);
        assert_eq!(query_only["research_status"], "not_performed");
        assert_eq!(query_only["research_assets"], json!([]));
        let disabled = InspirationService::attach_research_payload(json!({}), "", false);
        assert_eq!(disabled["research_status"], "not_requested");
    }

    #[test]
    fn inspiration_legacy_requests_and_validation_limits_remain_supported() {
        let request: super::GenerateOptionsRequest =
            serde_json::from_value(json!({"step":"title","context":{"initial_idea":"旧请求"}}))
                .unwrap();
        assert_eq!(request.enable_web_research, None);
        let quick: super::QuickGenerateRequest =
            serde_json::from_value(json!({"title":"旧书名"})).unwrap();
        assert!(quick.context.is_null());
        for invalid in [
            json!({}),
            json!({"options":[1,"乙","丙"]}),
            json!({"options":[" ","乙","丙"]}),
            json!({"options":["a","A!","丙"]}),
            json!({"options":["人".repeat(501),"乙","丙"]}),
        ] {
            assert!(InspirationService::validate_options("title", &invalid).is_err());
        }
        assert!(InspirationService::validate_options(
            "description",
            &json!({"options":["短","太短","仍短"]})
        )
        .is_err());
    }
}
