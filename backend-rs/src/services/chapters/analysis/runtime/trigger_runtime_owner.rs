use chrono::Utc;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter,
    TransactionTrait,
};
use serde_json::{json, Value};

use crate::ai::service::AIService;
use crate::models::{analysis_task, chapter, project};
use crate::services::chapters::access::{load_accessible_chapter, LoadAccessibleChapterError};
use crate::services::chapters::analysis::analyze::{
    apply_analysis_task_state_by_id, build_analysis_task_active_model, AnalysisTaskClaim,
    AnalysisTaskIdentity, AnalysisTaskStage, CreateChapterAnalysisTaskError,
};
use crate::services::chapters::analysis::runtime::analysis_payload_owner::{
    build_analysis_runtime_chapter_model, build_generated_chapter_analysis_overrides,
};
use crate::services::chapters::analysis::runtime::persistence_owner::persist_chapter_analysis_result;
use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;
use crate::services::chapters::batch_generation::runtime_state::chapter_commit::{
    self, ChapterAttempt,
};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::crud::ChapterService;
use crate::services::chapters::generation::contract_prepare::{
    build_chapter_review_contract, prepare_chapter_analysis_story_packet,
    project_story_packet_to_analysis_prompt_context,
};
use crate::services::chapters::generation::execution_contract::prepare_role_aware_generation_execution_config_with_provider_payload;
use crate::services::chapters::generation::history_persistence::SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR;
use crate::services::chapters::generation::prompt::build_placeholder_prompt_context_provider_payload;
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::generation::{GenerationAttempt, MODEL_HEARTBEAT_INTERVAL};
use crate::services::generation::contract::GenerationIntentKind;
use crate::services::generation::controlled_generation_guidance::append_controlled_generation_guidance;
use crate::services::generation::execution_audit::{
    build_generation_execution_audit, GenerationExecutionAuditV1,
    GENERATION_EXECUTION_AUDIT_HISTORY_FIELD,
};
use crate::services::novel_autopilot::failure_diagnostic::NovelAutopilotProviderFailureHint;
use crate::services::prompts::prompt_template::PromptTemplateService;
use crate::services::wizard::setup::clean_json_response;
use crate::services::workflows::cooperative_cancellation::CooperativeCancellationToken;

#[derive(Debug)]
pub enum PrepareChapterAnalysisTriggerError {
    Chapter(LoadAccessibleChapterError),
    Create(CreateChapterAnalysisTaskError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChapterAnalysisTaskCreateState {
    pub(crate) task_id: String,
    pub(crate) chapter_id: String,
    project_id: String,
}

impl ChapterAnalysisTaskCreateState {
    pub(crate) fn new(task_id: String, chapter_id: String, project_id: String) -> Self {
        Self {
            task_id,
            chapter_id,
            project_id,
        }
    }

    fn identity<'a>(&'a self, user_id: &'a str) -> AnalysisTaskIdentity<'a> {
        AnalysisTaskIdentity {
            task_id: &self.task_id,
            chapter_id: &self.chapter_id,
            project_id: &self.project_id,
            user_id,
        }
    }

    pub(crate) fn task_id(&self) -> &str {
        &self.task_id
    }

    pub(crate) fn compatibility_payload(&self) -> Value {
        json!({
            "task_id": self.task_id,
            "chapter_id": self.chapter_id,
            "status": "pending",
            "message": "章节分析任务已创建",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreparedChapterAnalysisTriggerExecution {
    create_state: ChapterAnalysisTaskCreateState,
}

impl PreparedChapterAnalysisTriggerExecution {
    fn new(create_state: ChapterAnalysisTaskCreateState) -> Self {
        Self { create_state }
    }

    pub(crate) fn task_id(&self) -> &str {
        self.create_state.task_id()
    }

    pub(crate) async fn execute(
        self,
        db: &DatabaseConnection,
        user_id: &str,
        batch: Option<&ChapterAttempt<'_>>,
    ) -> Result<Value, String> {
        execute_prepared_chapter_analysis_trigger(db, user_id, &self.create_state, batch).await
    }

    #[cfg(test)]
    pub(crate) fn from_create_state(create_state: ChapterAnalysisTaskCreateState) -> Self {
        Self::new(create_state)
    }
}

async fn load_created_analysis_task_payload(
    db: &DatabaseConnection,
    user_id: &str,
    create_state: &ChapterAnalysisTaskCreateState,
) -> Result<Value, String> {
    let task = analysis_task::Entity::find()
        .filter(create_state.identity(user_id).condition())
        .one(db)
        .await
        .map_err(|error| error.to_string())?;

    analysis_task_status_payload(db, &create_state.chapter_id, task)
        .await
        .map_err(|error| error.to_string())
}

pub(crate) fn build_chapter_analysis_task_create_response_payload(
    status_payload: Value,
    create_state: &ChapterAnalysisTaskCreateState,
) -> Value {
    let mut payload = match status_payload {
        Value::Object(payload) => payload,
        _ => serde_json::Map::new(),
    };

    if let Value::Object(summary_fields) = create_state.compatibility_payload() {
        payload.extend(summary_fields);
    }

    Value::Object(payload)
}

async fn build_chapter_analysis_prompt(
    db: &DatabaseConnection,
    chapter_model: &chapter::Model,
    project_model: &project::Model,
) -> Result<String, String> {
    let template = PromptTemplateService::system_template_info("PLOT_ANALYSIS")
        .ok_or_else(|| "找不到章节分析模板 PLOT_ANALYSIS".to_string())?;
    let packet = prepare_chapter_analysis_story_packet(db, project_model, chapter_model).await?;
    let review_contract = build_chapter_review_contract(packet)?;
    let prompt_context =
        project_story_packet_to_analysis_prompt_context(&review_contract.story_packet)?;

    PromptTemplateService::format_prompt(&template.content, &prompt_context.into_prompt_params())
}

#[derive(Debug)]
struct ExecutedChapterReview {
    content: String,
    audit: GenerationExecutionAuditV1,
    provider_hint: NovelAutopilotProviderFailureHint,
}

#[derive(Debug)]
pub(crate) enum ChapterAnalysisAutopilotRuntimeError {
    Cancelled,
    Context(&'static str),
    Configuration {
        message: String,
        provider_hint: Option<NovelAutopilotProviderFailureHint>,
    },
    Provider {
        message: String,
        provider_hint: NovelAutopilotProviderFailureHint,
    },
    ResponseInvalid {
        provider_hint: NovelAutopilotProviderFailureHint,
    },
}

impl ChapterAnalysisAutopilotRuntimeError {
    fn into_legacy_message(self) -> String {
        match self {
            Self::Cancelled => "chapter analysis was cancelled".to_string(),
            Self::Context(source) => format!("chapter analysis context invalid: {source}"),
            Self::Configuration { message, .. } | Self::Provider { message, .. } => message,
            Self::ResponseInvalid { .. } => "chapter analysis result must be an object".to_string(),
        }
    }
}

fn finalize_chapter_review_prompt(prompt: String, additional_guidance: Option<&str>) -> String {
    append_controlled_generation_guidance(prompt, additional_guidance)
}

async fn execute_chapter_review_prompt(
    db: &DatabaseConnection,
    user_id: &str,
    prompt: String,
    additional_guidance: Option<&str>,
) -> Result<ExecutedChapterReview, ChapterAnalysisAutopilotRuntimeError> {
    let prepared = prepare_role_aware_generation_execution_config_with_provider_payload(
        db,
        user_id,
        GenerationIntentKind::ChapterReview,
        None,
        build_placeholder_prompt_context_provider_payload(),
    )
    .await
    .map_err(
        |message| ChapterAnalysisAutopilotRuntimeError::Configuration {
            message,
            provider_hint: None,
        },
    )?;
    let provider_hint = NovelAutopilotProviderFailureHint::from_ai_config(&prepared.ai_config);
    let role_policy_context = prepared.role_policy_context.ok_or_else(|| {
        ChapterAnalysisAutopilotRuntimeError::Configuration {
            message: "chapter review role policy context is missing".to_string(),
            provider_hint: Some(provider_hint.clone()),
        }
    })?;
    let prompt = finalize_chapter_review_prompt(prompt, additional_guidance);
    let tracked = AIService::new(prepared.ai_config)
        .generate_text_tracked(
            &prompt,
            None,
            None,
            role_policy_context.allow_model_fallback,
        )
        .await
        .map_err(|error| ChapterAnalysisAutopilotRuntimeError::Provider {
            message: error.error.message,
            provider_hint: NovelAutopilotProviderFailureHint {
                http_status: error.error.status_code,
                retry_after_seconds: error.error.retry_after_seconds,
                ..provider_hint.clone()
            },
        })?;
    let audit =
        build_generation_execution_audit(&role_policy_context.resolved_policy, &tracked.execution)
            .map_err(|_| ChapterAnalysisAutopilotRuntimeError::Context("execution_audit"))?;

    Ok(ExecutedChapterReview {
        content: tracked.response.content,
        audit,
        provider_hint,
    })
}

fn attach_chapter_review_execution_audit(
    analysis_result: &mut Value,
    audit: &GenerationExecutionAuditV1,
) -> Result<(), String> {
    let payload = analysis_result
        .as_object_mut()
        .ok_or_else(|| "chapter analysis result must be an object".to_string())?;
    let audit_value = serde_json::to_value(audit).map_err(|error| error.to_string())?;
    payload.insert(
        GENERATION_EXECUTION_AUDIT_HISTORY_FIELD.to_string(),
        audit_value,
    );
    Ok(())
}

pub(crate) async fn generate_chapter_analysis_payload_for_autopilot_typed(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_id: &str,
    additional_guidance: Option<&str>,
    cancellation_token: Option<&CooperativeCancellationToken>,
) -> Result<
    (chapter::Model, Value, NovelAutopilotProviderFailureHint),
    ChapterAnalysisAutopilotRuntimeError,
> {
    if cancellation_token.is_some_and(CooperativeCancellationToken::is_cancelled) {
        return Err(ChapterAnalysisAutopilotRuntimeError::Cancelled);
    }
    let chapter_model = ChapterService::get(db, chapter_id, user_id)
        .await
        .map_err(|_| ChapterAnalysisAutopilotRuntimeError::Context("chapter_load"))?
        .ok_or(ChapterAnalysisAutopilotRuntimeError::Context(
            "chapter_not_found",
        ))?;
    if chapter_model
        .content
        .as_deref()
        .is_none_or(|content| content.trim().is_empty())
    {
        return Err(ChapterAnalysisAutopilotRuntimeError::Context(
            "chapter_content_empty",
        ));
    }
    let project_model = project::Entity::find_by_id(&chapter_model.project_id)
        .one(db)
        .await
        .map_err(|_| ChapterAnalysisAutopilotRuntimeError::Context("project_load"))?
        .ok_or(ChapterAnalysisAutopilotRuntimeError::Context(
            "project_not_found",
        ))?;
    if project_model.user_id != user_id {
        return Err(ChapterAnalysisAutopilotRuntimeError::Context(
            "project_not_found",
        ));
    }

    let prompt = build_chapter_analysis_prompt(db, &chapter_model, &project_model)
        .await
        .map_err(|_| ChapterAnalysisAutopilotRuntimeError::Context("prompt_context"))?;
    if cancellation_token.is_some_and(CooperativeCancellationToken::is_cancelled) {
        return Err(ChapterAnalysisAutopilotRuntimeError::Cancelled);
    }
    let executed = execute_chapter_review_prompt(db, user_id, prompt, additional_guidance).await?;
    if cancellation_token.is_some_and(CooperativeCancellationToken::is_cancelled) {
        return Err(ChapterAnalysisAutopilotRuntimeError::Cancelled);
    }
    let cleaned = clean_json_response(&executed.content);
    let parsed: Value = serde_json::from_str(&cleaned).map_err(|_| {
        ChapterAnalysisAutopilotRuntimeError::ResponseInvalid {
            provider_hint: executed.provider_hint.clone(),
        }
    })?;
    if !parsed.is_object() {
        return Err(ChapterAnalysisAutopilotRuntimeError::ResponseInvalid {
            provider_hint: executed.provider_hint,
        });
    }
    Ok((chapter_model, parsed, executed.provider_hint))
}

// 独立分析只有一次 pending → running 领取。批次子任务使用批次快照，不能在这里续期。
pub(super) async fn refresh_analysis_heartbeat(
    db: &impl ConnectionTrait,
    task: &analysis_task::Model,
    now: chrono::NaiveDateTime,
) -> Result<bool, sea_orm::DbErr> {
    use analysis_task::Column;
    use sea_orm::{sea_query::Expr, Condition, QuerySelect};
    let Some(started) = task.started_at else {
        return Ok(false);
    };
    let current = AnalysisTaskIdentity::from(task).running_condition(db, started);
    let updated = analysis_task::Entity::update_many()
        .col_expr(Column::HeartbeatAt, Expr::value(now))
        .filter(current.clone())
        .filter(
            Condition::any()
                .add(Column::HeartbeatAt.is_null())
                .add(Column::HeartbeatAt.lt(now)),
        )
        .exec(db)
        .await?;
    if updated.rows_affected == 1 {
        return Ok(true);
    }
    // 时钟回拨或相同时间不倒写，也不据此判定任务已终止。
    Ok(analysis_task::Entity::find()
        .filter(current)
        .select_only()
        .column(Column::Id)
        .into_tuple::<String>()
        .one(db)
        .await?
        .is_some())
}

async fn wait_for_independent_analysis<T>(
    db: &DatabaseConnection,
    task: &analysis_task::Model,
    model: impl std::future::Future<Output = Result<T, String>>,
    interval: std::time::Duration,
) -> Result<T, String> {
    if !refresh_analysis_heartbeat(db, task, Utc::now().naive_utc())
        .await
        .map_err(|e| e.to_string())?
    {
        return Err(AnalysisTaskStage::STATE_CHANGED_ERROR.into());
    }
    let watch = async {
        loop {
            tokio::time::sleep(interval).await;
            match refresh_analysis_heartbeat(db, task, Utc::now().naive_utc()).await {
                Ok(true) => {}
                Ok(false) => return Err(AnalysisTaskStage::STATE_CHANGED_ERROR.into()),
                Err(_) => tracing::warn!(task_id = %task.id, "独立分析心跳失败，将稍后重试"),
            }
        }
    };
    tokio::select! {
        biased;
        result = watch => result,
        result = model => result,
    }
}

async fn execute_and_persist_chapter_review(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_model: &chapter::Model,
    project_model: &project::Model,
    task: Option<&analysis_task::Model>,
    expected_persisted_content_digest: &str,
    attempt: GenerationAttempt<'_>,
) -> Result<Value, String> {
    let prompt = build_chapter_analysis_prompt(db, chapter_model, project_model).await?;
    let model = async {
        execute_chapter_review_prompt(db, user_id, prompt, None)
            .await
            .map_err(ChapterAnalysisAutopilotRuntimeError::into_legacy_message)
    };
    let executed = match (attempt, task) {
        (GenerationAttempt::Direct, Some(task)) => {
            wait_for_independent_analysis(db, task, model, MODEL_HEARTBEAT_INTERVAL).await?
        }
        _ => attempt.wait_for_model(db, model).await?,
    };
    let cleaned = clean_json_response(&executed.content);
    let parsed: Value =
        serde_json::from_str(&cleaned).map_err(|error| format!("JSON解析失败: {}", error))?;
    let mut persisted = persist_chapter_analysis_result(
        db,
        user_id,
        chapter_model,
        task.map(AnalysisTaskClaim::try_from).transpose()?,
        expected_persisted_content_digest,
        &parsed,
        attempt,
    )
    .await?;
    attach_chapter_review_execution_audit(&mut persisted, &executed.audit)?;
    Ok(persisted)
}

async fn mark_analysis_task_running(
    db: &impl ConnectionTrait,
    task: AnalysisTaskIdentity<'_>,
) -> Result<analysis_task::Model, sea_orm::DbErr> {
    let updated = apply_analysis_task_state_by_id(
        db,
        task,
        AnalysisTaskStage::Running,
        None,
        Utc::now().naive_utc(),
    )
    .await?;
    updated
        .filter(|row| row.started_at.is_some())
        .ok_or_else(|| sea_orm::DbErr::Custom(AnalysisTaskStage::STATE_CHANGED_ERROR.to_string()))
}

async fn mark_analysis_task_failed(
    db: &impl ConnectionTrait,
    task: &analysis_task::Model,
    error_message: String,
) -> Result<bool, sea_orm::DbErr> {
    let started = task
        .started_at
        .ok_or_else(|| sea_orm::DbErr::Custom(AnalysisTaskStage::STATE_CHANGED_ERROR.into()))?;
    let failed = apply_analysis_task_state_by_id(
        db,
        task.into(),
        AnalysisTaskStage::Failed(started),
        Some(error_message),
        Utc::now().naive_utc(),
    )
    .await?;
    Ok(failed.is_some())
}

async fn create_chapter_analysis_task(
    db: &impl ConnectionTrait,
    user_id: &str,
    chapter_model: &chapter::Model,
) -> Result<ChapterAnalysisTaskCreateState, CreateChapterAnalysisTaskError> {
    if chapter_model
        .content
        .as_deref()
        .is_none_or(|text| text.trim().is_empty())
    {
        return Err(CreateChapterAnalysisTaskError::ChapterEmpty);
    }

    let project_model = project::Entity::find_by_id(&chapter_model.project_id)
        .one(db)
        .await
        .map_err(|error| CreateChapterAnalysisTaskError::Internal(error.to_string()))?
        .ok_or(CreateChapterAnalysisTaskError::ProjectMissing)?;

    if project_model.user_id != user_id {
        return Err(CreateChapterAnalysisTaskError::ProjectMissing);
    }

    let now = Utc::now().naive_utc();
    let task = build_analysis_task_active_model(&chapter_model.id, user_id, &project_model.id, now);

    let task = task
        .insert(db)
        .await
        .map_err(|error| CreateChapterAnalysisTaskError::Internal(error.to_string()))?;

    Ok(ChapterAnalysisTaskCreateState::new(
        task.id,
        task.chapter_id,
        task.project_id,
    ))
}

pub(crate) async fn prepare_chapter_analysis_trigger(
    db: &impl ConnectionTrait,
    chapter_id: &str,
    user_id: &str,
) -> Result<ChapterAnalysisTaskCreateState, PrepareChapterAnalysisTriggerError> {
    let chapter = load_accessible_chapter(db, chapter_id, user_id)
        .await
        .map_err(PrepareChapterAnalysisTriggerError::Chapter)?;

    create_chapter_analysis_task(db, user_id, &chapter)
        .await
        .map_err(PrepareChapterAnalysisTriggerError::Create)
}

pub(crate) async fn prepare_chapter_analysis_execution(
    db: &impl ConnectionTrait,
    chapter_id: &str,
    user_id: &str,
) -> Result<PreparedChapterAnalysisTriggerExecution, PrepareChapterAnalysisTriggerError> {
    let create_state = prepare_chapter_analysis_trigger(db, chapter_id, user_id).await?;

    Ok(PreparedChapterAnalysisTriggerExecution::new(create_state))
}

pub(crate) fn dispatch_prepared_chapter_analysis_trigger(
    db: DatabaseConnection,
    user_id: String,
    create_state: ChapterAnalysisTaskCreateState,
) {
    tokio::spawn(async move {
        execute_chapter_analysis_background(db, user_id, create_state).await;
    });
}

pub async fn trigger_chapter_analysis_write_workflow(
    db: &DatabaseConnection,
    chapter_id: &str,
    user_id: &str,
) -> Result<Value, PrepareChapterAnalysisTriggerError> {
    let create_state = prepare_chapter_analysis_trigger(db, chapter_id, user_id).await?;
    let payload = load_created_analysis_task_payload(db, user_id, &create_state)
        .await
        .map_err(|error| {
            PrepareChapterAnalysisTriggerError::Create(CreateChapterAnalysisTaskError::Internal(
                error,
            ))
        })?;

    dispatch_prepared_chapter_analysis_trigger(
        db.clone(),
        user_id.to_string(),
        create_state.clone(),
    );

    Ok(build_chapter_analysis_task_create_response_payload(
        payload,
        &create_state,
    ))
}

pub async fn analyze_chapter_now(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_id: &str,
) -> Result<Value, CreateChapterAnalysisTaskError> {
    analyze_chapter_now_with_overrides(db, user_id, chapter_id, None, GenerationAttempt::Direct)
        .await
}

pub async fn analyze_chapter_now_with_overrides(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_id: &str,
    generated: Option<&GeneratedChapterResult>,
    attempt: GenerationAttempt<'_>,
) -> Result<Value, CreateChapterAnalysisTaskError> {
    let chapter_model = ChapterService::get(db, chapter_id, user_id)
        .await
        .map_err(CreateChapterAnalysisTaskError::Internal)?
        .ok_or(CreateChapterAnalysisTaskError::ProjectMissing)?;
    let expected_persisted_content_digest =
        chapter_content_digest(chapter_model.content.as_deref().unwrap_or_default());
    // 生成提交后、分析读取前也可能发生编辑。先比较未裁剪的落库原文，候选稿允许独立输入。
    if matches!(attempt, GenerationAttempt::Single(..))
        && generated.is_some_and(|result| {
            result.writes_chapter_content()
                && chapter_model.content.as_deref() != Some(result.content.as_str())
        })
    {
        return Err(CreateChapterAnalysisTaskError::Internal(
            SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.into(),
        ));
    }
    let overrides = generated
        .map(build_generated_chapter_analysis_overrides)
        .unwrap_or_default();
    let effective_chapter_model = build_analysis_runtime_chapter_model(&chapter_model, &overrides);

    let chapter_content = effective_chapter_model
        .content
        .as_deref()
        .unwrap_or_default();
    if chapter_content.trim().is_empty() {
        return Err(CreateChapterAnalysisTaskError::ChapterEmpty);
    }

    let project_model = project::Entity::find_by_id(&effective_chapter_model.project_id)
        .one(db)
        .await
        .map_err(|error| CreateChapterAnalysisTaskError::Internal(error.to_string()))?
        .ok_or(CreateChapterAnalysisTaskError::ProjectMissing)?;
    if project_model.user_id != user_id {
        return Err(CreateChapterAnalysisTaskError::ProjectMissing);
    }

    let persisted = execute_and_persist_chapter_review(
        db,
        user_id,
        &effective_chapter_model,
        &project_model,
        None,
        &expected_persisted_content_digest,
        attempt,
    )
    .await
    .map_err(CreateChapterAnalysisTaskError::Internal)?;

    Ok(json!({
        "success": true,
        "message": format!(
            "分析完成,提取了{}条记忆",
            persisted["memories_count"].as_u64().unwrap_or(0)
        ),
        "analysis": persisted["analysis"].clone(),
        "memories_count": persisted["memories_count"].clone(),
        "foreshadow_stats": persisted["foreshadow_stats"].clone(),
        "generation_execution_audit": persisted[GENERATION_EXECUTION_AUDIT_HISTORY_FIELD].clone(),
    }))
}

pub(crate) async fn analyze_generated_chapter_follow_up(
    db: &DatabaseConnection,
    user_id: &str,
    generated: &GeneratedChapterResult,
    attempt: GenerationAttempt<'_>,
) -> Result<Value, CreateChapterAnalysisTaskError> {
    analyze_chapter_now_with_overrides(db, user_id, &generated.chapter_id, Some(generated), attempt)
        .await
}

async fn perform_prepared_chapter_analysis_trigger(
    db: &DatabaseConnection,
    task: &analysis_task::Model,
    batch: Option<&ChapterAttempt<'_>>,
) -> Result<Value, String> {
    let user_id = task.user_id.as_str();
    let chapter_id = &task.chapter_id;

    let chapter_model = ChapterService::get(db, chapter_id, user_id)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "章节不存在或内容为空".to_string())?;

    if chapter_model.project_id != task.project_id {
        return Err("项目不存在".to_string());
    }
    let chapter_content = chapter_model.content.as_deref().unwrap_or_default();
    if chapter_content.trim().is_empty() {
        return Err("章节不存在或内容为空".to_string());
    }

    let project_model = project::Entity::find_by_id(&chapter_model.project_id)
        .one(db)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "项目不存在".to_string())?;

    if project_model.user_id != user_id {
        return Err("项目不存在".to_string());
    }

    let expected_persisted_content_digest = chapter_content_digest(chapter_content);
    execute_and_persist_chapter_review(
        db,
        user_id,
        &chapter_model,
        &project_model,
        Some(task),
        &expected_persisted_content_digest,
        batch.map_or(GenerationAttempt::Direct, GenerationAttempt::Batch),
    )
    .await
}

pub(crate) async fn execute_prepared_chapter_analysis_trigger(
    db: &DatabaseConnection,
    user_id: &str,
    create_state: &ChapterAnalysisTaskCreateState,
    batch: Option<&ChapterAttempt<'_>>,
) -> Result<Value, String> {
    // 未领取到任务的执行者不能把其他执行者的运行状态改成失败。
    let task = create_state.identity(user_id);
    let txn = match batch {
        Some(attempt) => attempt.begin_child_transition(db, task, "pending").await?,
        None => db.begin().await.map_err(|e| e.to_string())?,
    };
    let claimed = mark_analysis_task_running(&txn, task)
        .await
        .map_err(|e| e.to_string())?;
    txn.commit().await.map_err(|e| e.to_string())?;
    let run = perform_prepared_chapter_analysis_trigger(db, &claimed, batch).await;

    if let Err(error_message) = &run {
        if let Some(attempt) = batch {
            let txn = attempt.begin_child_transition(db, task, "running").await?;
            let failed = mark_analysis_task_failed(&txn, &claimed, error_message.clone())
                .await
                .map_err(|e| e.to_string())?;
            if !failed {
                return Err(chapter_commit::STALE.into());
            }
            txn.commit().await.map_err(|e| e.to_string())?;
        } else if mark_analysis_task_failed(db, &claimed, error_message.clone())
            .await
            .is_err()
        {
            tracing::warn!(task_id = %claimed.id, "独立分析失败状态写入异常");
        }
    }

    run
}

async fn execute_chapter_analysis_background(
    db: DatabaseConnection,
    user_id: String,
    create_state: ChapterAnalysisTaskCreateState,
) {
    let _ = execute_prepared_chapter_analysis_trigger(&db, &user_id, &create_state, None).await;
}

pub(crate) fn build_chapter_analysis_trigger_runtime_owner_contract() -> Value {
    json!({
        "owner": "chapter_analysis_runtime_service::trigger_runtime_owner",
        "scope": "analysis_task_create_prompt_build_ai_trigger_and_background_execution",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/analysis/runtime.rs",
            "backend-rs/src/services/chapters/analysis/runtime/trigger_runtime_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime/analysis_payload_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime/persistence_owner.rs",
            "backend-rs/src/services/chapters/analysis/analyze.rs"
        ],
        "behavior_contract": {
            "task_create_state_owner": "ChapterAnalysisTaskCreateState",
            "task_prepare_owner": "prepare_chapter_analysis_trigger",
            "task_execution_prepare_owner": "prepare_chapter_analysis_execution",
            "task_dispatch_owner": "dispatch_prepared_chapter_analysis_trigger",
            "background_runtime_owner": "execute_prepared_chapter_analysis_trigger",
            "follow_up_analysis_owner": "analyze_generated_chapter_follow_up",
            "direct_analysis_owner": "analyze_chapter_now_with_overrides",
            "prompt_owner": "build_chapter_analysis_prompt",
            "review_execution_owner": "execute_and_persist_chapter_review",
            "review_generation_intent": "chapter_review",
            "role_aware_config_owner": "prepare_role_aware_generation_execution_config_with_provider_payload",
            "tracked_ai_owner": "AIService::generate_text_tracked",
            "execution_audit_owner": "build_generation_execution_audit",
            "audit_result_boundary": "additive_generation_execution_audit_without_generation_history_write",
            "failed_task_recovery_owner": "mark_analysis_task_failed"
        },
        "validation_boundary": [
            "cargo test chapter_analysis_runtime_service",
            "cargo check"
        ],
        "rollback_boundary": {
            "python_source_map_retained": false,
            "same_round_python_edit_required": false
        }
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{
        attach_chapter_review_execution_audit,
        build_chapter_analysis_trigger_runtime_owner_contract, finalize_chapter_review_prompt,
    };
    use crate::services::generation::execution_audit::{
        GenerationExecutionAuditV1, GENERATION_EXECUTION_AUDIT_HISTORY_FIELD,
        GENERATION_EXECUTION_AUDIT_SCHEMA_VERSION,
    };
    use crate::services::generation::role_model_policy::{
        GenerationRole, ModelSelectionSource, ROLE_MODEL_POLICY_SCHEMA_VERSION,
    };

    fn reviewer_audit() -> GenerationExecutionAuditV1 {
        GenerationExecutionAuditV1 {
            schema_version: GENERATION_EXECUTION_AUDIT_SCHEMA_VERSION.to_string(),
            role: GenerationRole::Reviewer,
            policy_schema_version: ROLE_MODEL_POLICY_SCHEMA_VERSION.to_string(),
            policy_digest: "review-policy-digest".to_string(),
            requested_provider: None,
            requested_model: None,
            resolved_provider: "openai".to_string(),
            resolved_model: "review-model".to_string(),
            actual_provider: "openai".to_string(),
            actual_model: "review-model".to_string(),
            provider_source: ModelSelectionSource::GlobalSettings,
            model_source: ModelSelectionSource::GlobalSettings,
            fallbacks: Vec::new(),
            endpoint_summary: None,
        }
    }

    #[test]
    fn should_append_guidance_only_to_autopilot_review_prompt() {
        let base_prompt = "Return strict chapter review JSON.".to_string();

        assert_eq!(
            finalize_chapter_review_prompt(base_prompt.clone(), None),
            base_prompt
        );

        let guided = finalize_chapter_review_prompt(
            base_prompt.clone(),
            Some("加强人物动机，但不能改变 JSON 输出结构"),
        );
        assert!(guided.starts_with(&base_prompt));
        assert!(guided.contains("<autopilot_additional_guidance>"));
        assert!(guided.contains("加强人物动机，但不能改变 JSON 输出结构"));
    }

    #[test]
    fn should_attach_reviewer_audit_to_additive_analysis_result() {
        let mut result = json!({
            "analysis": {"plot_stage": "development"},
            "memories_count": 2,
            "generated_content": {
                "generation_contract": {
                    "input_digest": "writer-input-digest"
                },
                "generation_execution_audit": {
                    "role": "writer",
                    "actual_model": "writer-model"
                }
            }
        });

        attach_chapter_review_execution_audit(&mut result, &reviewer_audit())
            .expect("attach reviewer audit");

        let audit = &result[GENERATION_EXECUTION_AUDIT_HISTORY_FIELD];
        assert_eq!(audit["role"], "reviewer");
        assert_eq!(audit["actual_model"], "review-model");
        assert!(audit.get("prompt").is_none());
        assert!(audit.get("content").is_none());
        let serialized_audit = serde_json::to_string(audit).expect("serialize reviewer audit");
        assert!(!serialized_audit.to_ascii_lowercase().contains("api_key"));
        assert!(!serialized_audit
            .to_ascii_lowercase()
            .contains("authorization"));
        assert!(!serialized_audit.contains("https://"));
        assert_eq!(result["memories_count"], 2);
        assert_eq!(
            result["generated_content"]["generation_contract"]["input_digest"],
            "writer-input-digest"
        );
        assert_eq!(
            result["generated_content"]["generation_execution_audit"]["role"],
            "writer"
        );
        assert_eq!(
            result["generated_content"]["generation_execution_audit"]["actual_model"],
            "writer-model"
        );
    }

    #[tokio::test]
    async fn rejected_analysis_claim_cannot_fail_the_active_executor() {
        use super::{
            analysis_task, build_analysis_task_active_model, chapter,
            execute_prepared_chapter_analysis_trigger, mark_analysis_task_running,
            AnalysisTaskStage, ChapterAnalysisTaskCreateState,
        };
        use sea_orm::{ActiveModelTrait, ConnectionTrait, Database, EntityTrait, Schema};

        let db = Database::connect("sqlite::memory:").await.unwrap();
        let backend = db.get_database_backend();
        let schema = Schema::new(backend);
        for table in [
            schema.create_table_from_entity(analysis_task::Entity),
            schema.create_table_from_entity(chapter::Entity),
        ] {
            db.execute(backend.build(&table)).await.unwrap();
        }
        for claimed in [true, false] {
            let task = build_analysis_task_active_model(
                "missing",
                "user",
                "project",
                chrono::Utc::now().naive_utc(),
            )
            .insert(&db)
            .await
            .unwrap();
            let state =
                ChapterAnalysisTaskCreateState::new(task.id, task.chapter_id, task.project_id);
            let read = || analysis_task::Entity::find_by_id(state.task_id()).one(&db);
            let pending = read().await.unwrap();
            let error = execute_prepared_chapter_analysis_trigger(&db, "other", &state, None)
                .await
                .unwrap_err();
            assert!(error.contains(AnalysisTaskStage::STATE_CHANGED_ERROR));
            assert_eq!(read().await.unwrap(), pending);
            if claimed {
                mark_analysis_task_running(&db, state.identity("user"))
                    .await
                    .unwrap();
            }
            let before = read().await.unwrap().unwrap();
            let error = execute_prepared_chapter_analysis_trigger(&db, "user", &state, None)
                .await
                .unwrap_err();
            let after = read().await.unwrap().unwrap();
            if claimed {
                assert!(error.contains(AnalysisTaskStage::STATE_CHANGED_ERROR));
                assert_eq!(after, before);
            } else {
                assert_eq!(error, "章节不存在或内容为空");
                assert_eq!(after.status, "failed");
                assert_eq!(after.error_message, Some(error));
                assert!(after.completed_at.is_some());
            }
        }
    }

    #[tokio::test]
    async fn independent_analysis_heartbeat_handles_write_failure_before_and_during_wait() {
        use super::{
            analysis_task, build_analysis_task_active_model, mark_analysis_task_running,
            wait_for_independent_analysis,
        };
        use sea_orm::{ActiveModelTrait, ConnectionTrait, Database, Schema, Statement};
        use tokio::time::{sleep, timeout, Duration};
        let db = Database::connect("sqlite::memory:").await.unwrap();
        let backend = db.get_database_backend();
        db.execute(
            backend.build(&Schema::new(backend).create_table_from_entity(analysis_task::Entity)),
        )
        .await
        .unwrap();
        let pending = build_analysis_task_active_model(
            "chapter",
            "user",
            "project",
            chrono::Utc::now().naive_utc(),
        )
        .insert(&db)
        .await
        .unwrap();
        let task = mark_analysis_task_running(&db, (&pending).into())
            .await
            .unwrap();
        let interval = Duration::from_millis(20);
        let model = async {
            // SQLite FAIL 保留此前写入的探针，确保确实经历过一次失败的心跳。
            db.execute_unprepared("CREATE TABLE attempts(n INTEGER);
                CREATE TRIGGER reject_heartbeat BEFORE UPDATE OF heartbeat_at ON analysis_tasks
                BEGIN INSERT INTO attempts VALUES (1); SELECT RAISE(FAIL, 'heartbeat rejected'); END;")
                .await.unwrap();
            loop {
                sleep(interval).await;
                if db
                    .query_one(Statement::from_string(
                        backend,
                        "SELECT n FROM attempts LIMIT 1",
                    ))
                    .await
                    .unwrap()
                    .is_some()
                {
                    return Ok(42);
                }
            }
        };
        let wait = wait_for_independent_analysis(&db, &task, model, interval);
        assert_eq!(timeout(Duration::from_secs(5), wait).await.unwrap(), Ok(42));
        let error = wait_for_independent_analysis::<()>(
            &db,
            &task,
            async {
                panic!("启动前无法确认执行权时不能调用模型");
            },
            interval,
        )
        .await
        .unwrap_err();
        assert!(error.contains("heartbeat rejected"));
    }

    #[tokio::test]
    async fn independent_analysis_heartbeat_stops_after_timeout_and_rejects_stale_launch() {
        use super::{
            analysis_task, build_analysis_task_active_model, mark_analysis_task_running,
            refresh_analysis_heartbeat, wait_for_independent_analysis, AnalysisTaskStage,
        };
        use crate::services::chapters::analysis::runtime::query_owner::analysis_task_status_payload;
        use chrono::{Duration, Utc};
        use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, Schema, Set};
        use tokio::time::{timeout, Duration as Wait};
        let db = crate::services::chapters::test_support::task_db().await;
        let backend = db.get_database_backend();
        db.execute(
            backend.build(&Schema::new(backend).create_table_from_entity(analysis_task::Entity)),
        )
        .await
        .unwrap();
        let now = Utc::now().naive_utc();
        let pending = build_analysis_task_active_model("chapter", "user", "project", now)
            .insert(&db)
            .await
            .unwrap();
        let claimed = mark_analysis_task_running(&db, (&pending).into())
            .await
            .unwrap();
        let mut old: analysis_task::ActiveModel = claimed.clone().into();
        old.started_at = Set(Some(now - Duration::minutes(12)));
        let task = old.update(&db).await.unwrap();
        let read = || analysis_task::Entity::find_by_id(&task.id).one(&db);
        let stale = wait_for_independent_analysis(
            &db,
            &claimed,
            async {
                panic!("过期执行者不能发起模型调用");
            },
            Wait::from_secs(1),
        )
        .await;
        assert_eq!(
            stale,
            Err::<(), _>(AnalysisTaskStage::STATE_CHANGED_ERROR.into())
        );
        assert!(
            !super::mark_analysis_task_failed(&db, &claimed, "迟到失败".into())
                .await
                .unwrap()
        );
        assert_eq!(read().await.unwrap(), Some(task.clone()));

        let model = async {
            let first = read().await.unwrap().unwrap();
            assert!(first.heartbeat_at.is_some());
            let mut expected = task.clone();
            expected.heartbeat_at = first.heartbeat_at;
            assert_eq!(first, expected);
            assert!(
                refresh_analysis_heartbeat(&db, &task, now - Duration::seconds(1))
                    .await
                    .unwrap()
            );
            assert_eq!(read().await.unwrap(), Some(first.clone()));
            let status = || analysis_task_status_payload(&db, &task.chapter_id, Some(task.clone()));
            assert_eq!(status().await.unwrap()["status"], "running");
            // 等待实际定时心跳，确认等待期间没有长事务占用连接。
            loop {
                if read().await.unwrap().unwrap().heartbeat_at > first.heartbeat_at {
                    break;
                }
                tokio::time::sleep(Wait::from_millis(5)).await;
            }
            let mut expired: analysis_task::ActiveModel = task.clone().into();
            expired.heartbeat_at = Set(Some(now - Duration::minutes(11)));
            expired.update(&db).await.unwrap();
            assert_eq!(status().await.unwrap()["auto_recovered"], true);
            std::future::pending::<Result<(), String>>().await
        };
        let wait = wait_for_independent_analysis(&db, &task, model, Wait::from_millis(100));
        let result = timeout(Wait::from_secs(5), wait).await.unwrap();
        assert_eq!(result.unwrap_err(), AnalysisTaskStage::STATE_CHANGED_ERROR);
        let failed = read().await.unwrap().unwrap();
        assert_eq!(failed.status, "failed");
        assert!(
            !refresh_analysis_heartbeat(&db, &task, Utc::now().naive_utc())
                .await
                .unwrap()
        );
        assert_eq!(read().await.unwrap(), Some(failed));
    }

    #[test]
    fn should_reject_non_object_analysis_result_for_audit_attachment() {
        let mut result = json!([]);

        let error = attach_chapter_review_execution_audit(&mut result, &reviewer_audit())
            .expect_err("reject non-object result");

        assert_eq!(error, "chapter analysis result must be an object");
    }

    #[test]
    fn should_publish_reviewer_tracked_execution_contract_without_history_write() {
        let contract = build_chapter_analysis_trigger_runtime_owner_contract();
        let behavior = &contract["behavior_contract"];

        assert_eq!(behavior["review_generation_intent"], "chapter_review");
        assert_eq!(
            behavior["role_aware_config_owner"],
            "prepare_role_aware_generation_execution_config_with_provider_payload"
        );
        assert_eq!(
            behavior["tracked_ai_owner"],
            "AIService::generate_text_tracked"
        );
        assert_eq!(
            behavior["execution_audit_owner"],
            "build_generation_execution_audit"
        );
        assert_eq!(
            behavior["audit_result_boundary"],
            "additive_generation_execution_audit_without_generation_history_write"
        );
    }
}
