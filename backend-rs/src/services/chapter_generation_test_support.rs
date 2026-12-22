//! 每次构造独立样本。业务参数与断言由调用方控制。
use super::{
    chapter_generation_execution_contract_service::{
        BatchGenerationRequestRuntimeState, PreparedGenerationExecutionConfig,
        SingleChapterGenerationExecutionInput,
    },
    chapter_generation_prompt_service::build_placeholder_prompt_context_provider_payload,
    chapter_quality_metrics_query_service::ChapterQualityMetricsFragments,
    chapter_single_generation_runtime_seed_service::RestoredSingleGenerationRuntimeState,
};
use crate::models::{batch_generation_snapshot, batch_generation_task, chapter};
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
