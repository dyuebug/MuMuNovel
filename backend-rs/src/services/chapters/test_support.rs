//! 每次构造独立样本。业务参数与断言由调用方控制。
use super::batch_generation::runtime_state::QueuedGeneration;
use crate::models::{batch_generation_snapshot, batch_generation_task, chapter};
use crate::services::{
    chapters::generation::execution_contract::{
        BatchGenerationRequestRuntimeState, PreparedGenerationExecutionConfig,
        SingleChapterGenerationExecutionInput,
    },
    chapters::generation::prompt::build_placeholder_prompt_context_provider_payload,
    chapters::quality_metrics_query::ChapterQualityMetricsFragments,
    chapters::single_generation::runtime_seed::RestoredSingleGenerationRuntimeState,
};
use chrono::Utc;
use sea_orm::{ConnectionTrait, Database, DatabaseConnection, Schema};
use serde_json::json;

pub(super) async fn task_db() -> DatabaseConnection {
    let db = Database::connect("sqlite::memory:")
        .await
        .expect("isolated task db");
    create_task_tables(&db).await;
    db
}

pub(super) async fn create_task_tables(db: &DatabaseConnection) {
    let builder = db.get_database_backend();
    let schema = Schema::new(builder);
    for table in [
        schema.create_table_from_entity(batch_generation_task::Entity),
        schema.create_table_from_entity(batch_generation_snapshot::Entity),
    ] {
        db.execute(builder.build(&table))
            .await
            .expect("create task fixture");
    }
}

/// 让第一次派发一直延迟到同一用户取消并恢复原任务后，不依赖睡眠或时间差。
pub(super) async fn requeue_before_claim(
    db: &DatabaseConnection,
    task: batch_generation_task::Model,
) -> (QueuedGeneration, QueuedGeneration) {
    use super::batch_generation::runtime_state::{
        cancel_owned_batch_generation_runtime_command, BatchGenerationResumeResetPersistencePlan,
        GenerationTaskWrite, ResumeBatchGenerationCommandState,
    };
    use super::generation::runtime::snapshot_persistence_owner::load_chapter_generation_snapshot;
    use sea_orm::EntityTrait;
    let id = task.id.clone();
    let user = task.user_id.clone();
    let old = GenerationTaskWrite::Create
        .persist(db, &id, task.into(), json!({"phase":"pending"}))
        .await
        .unwrap();
    let response = cancel_owned_batch_generation_runtime_command(db, &id, &user)
        .await
        .unwrap();
    assert_eq!(response["status"], "cancelled");
    assert!(response["checkpoint"]
        .get("generation_dispatch_id")
        .is_none());
    let cancelled = batch_generation_task::Entity::find_by_id(&id)
        .one(db)
        .await
        .unwrap()
        .unwrap();
    let snapshot = load_chapter_generation_snapshot(db, &id)
        .await
        .unwrap()
        .unwrap();
    let current =
        BatchGenerationResumeResetPersistencePlan::from_resume_task_with_existing_runtime_state(
            &ResumeBatchGenerationCommandState::from_task(&cancelled),
            None,
            snapshot.workflow_runtime_state,
        )
        .persist(db)
        .await
        .unwrap();
    assert_ne!(old, current);
    (old, current)
}

pub(super) async fn seed_resume_settings(db: &DatabaseConnection, user_id: &str) {
    use crate::models::settings;
    use sea_orm::{ActiveModelTrait, Set};
    let now = Utc::now().naive_utc();
    let settings = settings::ActiveModel {
        id: Set("settings-1".to_string()),
        user_id: Set(user_id.to_string()),
        api_provider: Set("openai".to_string()),
        api_key: Set("sk-resume-owner".to_string()),
        api_base_url: Set("https://api.example.com/v1".to_string()),
        api_backup_urls: Set(None),
        provider_type: Set("openai".to_string()),
        fallback_strategy: Set("manual".to_string()),
        azure_api_version: Set(None),
        llm_model: Set("stored-model".to_string()),
        temperature: Set(0.6),
        max_tokens: Set(2048),
        system_prompt: Set(Some("resume-owner-prompt".to_string())),
        preferences: Set(Some("{}".to_string())),
        created_at: Set(now),
        updated_at: Set(now),
    };
    settings.insert(db).await.expect("insert settings");
}

pub(super) fn prerequisite_test_chapter(
    chapter_number: i32,
    content: Option<&str>,
) -> chapter::Model {
    chapter::Model {
        id: format!("chapter-{chapter_number}"),
        project_id: "project-1".to_string(),
        chapter_number,
        title: format!("第{chapter_number}章"),
        content: content.map(str::to_string),
        summary: None,
        word_count: 0,
        status: "draft".to_string(),
        outline_id: None,
        sub_index: 0,
        expansion_plan: None,
        created_at: Utc::now().naive_utc(),
        updated_at: None,
    }
}

pub(super) fn execution_config() -> PreparedGenerationExecutionConfig {
    PreparedGenerationExecutionConfig {
        ai_config: crate::ai::AIConfig::default(),
        provider_payload: build_placeholder_prompt_context_provider_payload(),
        role_policy_context: None,
    }
}

pub(super) fn restored_inputs(
    request: &BatchGenerationRequestRuntimeState,
) -> (
    RestoredSingleGenerationRuntimeState,
    SingleChapterGenerationExecutionInput,
) {
    let input = SingleChapterGenerationExecutionInput {
        target_word_count: 2400,
        compat_options: request.compat_options.clone(),
        execution_config: execution_config(),
    };
    let restored = RestoredSingleGenerationRuntimeState::from_quality_fragments(
        json!({"phase":"pending", "status":"pending", "chapter_id":"chapter-9"}),
        request,
        ChapterQualityMetricsFragments {
            latest_quality_metrics: Some(json!({"overall_score": 84})),
            history_id: None,
            generated_at: None,
            quality_metrics_summary: Some(json!({
                "chapter_count": 2,
                "repair_guidance": {
                    "summary": "restored summary"
                }
            })),
            quality_metrics_history: Some(json!([
                {"overall_score": 80},
                {"overall_score": 84}
            ])),
            quality_metrics_summary_state: Some(json!({"chapter_count": 2})),
        },
        None,
    );
    (restored, input)
}
