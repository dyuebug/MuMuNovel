use chrono::Utc;
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection,
    EntityTrait, QueryFilter, Set, TransactionTrait,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::{chapter, plot_analysis};
use crate::services::chapter_analysis_runtime_service::analysis_payload_owner::{
    build_chapter_analysis_quality_metrics_payload, build_chapter_analysis_report, json_f64,
    json_i32, rebuild_analysis_memory_vector_index, replace_analysis_memories_after_persist,
    sync_analysis_foreshadows_after_persist,
};
use crate::services::chapter_analysis_runtime_service::state_sync_owner::{
    sync_analysis_character_states_after_persist, sync_analysis_organization_states_after_persist,
};
use crate::services::chapter_analysis_service::{
    apply_analysis_task_state_by_id, AnalysisTaskStage,
};
use crate::services::chapter_content_digest_service::chapter_content_digest;
use crate::services::chapter_generation_history_persistence_service::SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR;
use crate::services::chapter_single_generation_result_lifecycle_service::update_latest_generated_chapter_history_quality_metrics;

pub(crate) fn build_plot_analysis_active_model(
    chapter_model: &chapter::Model,
    payload: &Value,
    now: chrono::NaiveDateTime,
) -> plot_analysis::ActiveModel {
    let scores = payload.get("scores").cloned().unwrap_or(Value::Null);
    let conflict = payload.get("conflict").cloned().unwrap_or(Value::Null);
    let emotional_arc = payload.get("emotional_arc").cloned().unwrap_or(Value::Null);

    plot_analysis::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        project_id: Set(chapter_model.project_id.clone()),
        chapter_id: Set(chapter_model.id.clone()),
        source_content_digest: Set(chapter_model.content.as_deref().map(chapter_content_digest)),
        plot_stage: Set(payload
            .get("plot_stage")
            .and_then(Value::as_str)
            .map(str::to_string)),
        conflict_level: Set(Some(json_i32(
            conflict.get("level").and_then(Value::as_i64),
        ))),
        conflict_types: Set(conflict.get("types").cloned()),
        emotional_tone: Set(emotional_arc
            .get("primary_emotion")
            .and_then(Value::as_str)
            .map(str::to_string)),
        emotional_intensity: Set(json_f64(
            emotional_arc.get("intensity").and_then(Value::as_f64),
        )),
        emotional_curve: Set(emotional_arc
            .get("curve")
            .cloned()
            .or_else(|| emotional_arc.get("secondary_emotions").cloned())),
        hooks: Set(payload.get("hooks").cloned()),
        hooks_count: Set(payload
            .get("hooks")
            .and_then(Value::as_array)
            .map(|items| items.len() as i32)
            .unwrap_or(0)),
        hooks_avg_strength: Set(payload
            .get("hooks")
            .and_then(Value::as_array)
            .and_then(|items| {
                let strengths = items
                    .iter()
                    .filter_map(|item| item.get("strength").and_then(Value::as_f64))
                    .collect::<Vec<_>>();
                if strengths.is_empty() {
                    None
                } else {
                    Some(strengths.iter().sum::<f64>() / strengths.len() as f64)
                }
            })),
        foreshadows: Set(payload.get("foreshadows").cloned()),
        foreshadows_planted: Set(payload
            .get("foreshadows")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.get("type").and_then(Value::as_str) == Some("planted"))
                    .count() as i32
            })
            .unwrap_or(0)),
        foreshadows_resolved: Set(payload
            .get("foreshadows")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.get("type").and_then(Value::as_str) == Some("resolved"))
                    .count() as i32
            })
            .unwrap_or(0)),
        plot_points: Set(payload.get("plot_points").cloned()),
        plot_points_count: Set(payload
            .get("plot_points")
            .and_then(Value::as_array)
            .map(|items| items.len() as i32)
            .unwrap_or(0)),
        character_states: Set(payload.get("character_states").cloned()),
        scenes: Set(payload.get("scenes").cloned()),
        pacing: Set(payload
            .get("pacing")
            .and_then(Value::as_str)
            .map(str::to_string)),
        overall_quality_score: Set(json_f64(scores.get("overall").and_then(Value::as_f64))),
        pacing_score: Set(json_f64(scores.get("pacing").and_then(Value::as_f64))),
        engagement_score: Set(json_f64(scores.get("engagement").and_then(Value::as_f64))),
        coherence_score: Set(json_f64(scores.get("coherence").and_then(Value::as_f64))),
        analysis_report: Set(
            build_chapter_analysis_report(payload).or_else(|| Some(payload.to_string()))
        ),
        suggestions: Set(payload.get("suggestions").cloned()),
        word_count: Set(Some(chapter_model.word_count)),
        dialogue_ratio: Set(json_f64(
            payload.get("dialogue_ratio").and_then(Value::as_f64),
        )),
        description_ratio: Set(json_f64(
            payload.get("description_ratio").and_then(Value::as_f64),
        )),
        created_at: Set(Some(now)),
    }
}

pub(crate) async fn synchronize_chapter_analysis_derivatives<C>(
    db: &C,
    chapter_model: &chapter::Model,
    payload: &Value,
) -> Result<Value, String>
where
    C: ConnectionTrait,
{
    let quality_metrics_payload = build_chapter_analysis_quality_metrics_payload(payload);
    let memories_count =
        replace_analysis_memories_after_persist(db, chapter_model, payload).await?;
    let foreshadow_stats =
        sync_analysis_foreshadows_after_persist(db, chapter_model, payload).await?;
    let character_state_stats =
        sync_analysis_character_states_after_persist(db, chapter_model, payload).await?;
    let organization_state_stats =
        sync_analysis_organization_states_after_persist(db, chapter_model, payload).await?;

    if let Some(quality_metrics_payload) = quality_metrics_payload.as_ref() {
        let chapter_content = chapter_model.content.clone().unwrap_or_default();
        update_latest_generated_chapter_history_quality_metrics(
            db,
            &chapter_model.id,
            &chapter_content,
            quality_metrics_payload,
        )
        .await?;
    }

    Ok(json!({
        "quality_metrics": quality_metrics_payload,
        "memories_count": memories_count,
        "foreshadow_stats": foreshadow_stats,
        "character_state_stats": character_state_stats,
        "organization_state_stats": organization_state_stats,
    }))
}

pub(crate) async fn persist_chapter_analysis_result(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_model: &chapter::Model,
    task_id: &str,
    expected_persisted_content_digest: &str,
    payload: &Value,
) -> Result<Value, String> {
    let now = Utc::now().naive_utc();
    let txn = db.begin().await.map_err(|error| error.to_string())?;
    let current_chapter = chapter::Entity::find_by_id(&chapter_model.id)
        .one(&txn)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.to_string())?;
    let current_content_digest =
        chapter_content_digest(current_chapter.content.as_deref().unwrap_or_default());
    if current_content_digest != expected_persisted_content_digest {
        return Err(SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.to_string());
    }

    let mut chapter_fence = chapter::Entity::update_many()
        .col_expr(
            chapter::Column::Content,
            Expr::value(current_chapter.content.clone()),
        )
        .filter(chapter::Column::Id.eq(&chapter_model.id));
    chapter_fence = match current_chapter.content.as_ref() {
        Some(content) => chapter_fence.filter(chapter::Column::Content.eq(content)),
        None => chapter_fence.filter(chapter::Column::Content.is_null()),
    };
    if chapter_fence
        .exec(&txn)
        .await
        .map_err(|error| error.to_string())?
        .rows_affected
        != 1
    {
        return Err(SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.to_string());
    }

    // The digest fence proves the transaction is analyzing the current正文；保留其它最新派生字段，
    // 避免把分析启动时的旧章节快照写入分析和衍生数据。
    let analysis_chapter_model = current_chapter;
    let saved_analysis = build_plot_analysis_active_model(&analysis_chapter_model, payload, now)
        .insert(&txn)
        .await
        .map_err(|error| error.to_string())?;
    let derivatives =
        synchronize_chapter_analysis_derivatives(&txn, &analysis_chapter_model, payload).await?;

    if !task_id.trim().is_empty() {
        let completed =
            apply_analysis_task_state_by_id(&txn, task_id, AnalysisTaskStage::Completed, None, now)
                .await
                .map_err(|error| error.to_string())?;
        if completed.is_none() {
            return Err(AnalysisTaskStage::STATE_CHANGED_ERROR.to_string());
        }
    }
    txn.commit().await.map_err(|error| error.to_string())?;

    if let Err(error) =
        rebuild_analysis_memory_vector_index(db, user_id, &analysis_chapter_model, payload).await
    {
        tracing::warn!(
            chapter_id = %analysis_chapter_model.id,
            project_id = %analysis_chapter_model.project_id,
            error = %error,
            "chapter analysis memory vector projection refresh failed after database commit"
        );
    }

    Ok(json!({
        "analysis": saved_analysis,
        "quality_metrics": derivatives["quality_metrics"].clone(),
        "memories_count": derivatives["memories_count"].clone(),
        "foreshadow_stats": derivatives["foreshadow_stats"].clone(),
    }))
}

pub(crate) fn build_chapter_analysis_persistence_owner_contract() -> Value {
    json!({
        "owner": "chapter_analysis_runtime_service::persistence_owner",
        "scope": "plot_analysis_record_persist_memory_refresh_foreshadow_sync_character_and_organization_state_sync_quality_history_patch_and_task_completion",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapter_analysis_runtime_service.rs",
            "backend-rs/src/services/chapter_analysis_runtime_service/persistence_owner.rs",
            "backend-rs/src/services/chapter_analysis_runtime_service/analysis_payload_owner.rs",
            "backend-rs/src/services/chapter_analysis_runtime_service/state_sync_owner.rs"
        ],
        "behavior_contract": {
            "entrypoint": "persist_chapter_analysis_result",
            "analysis_record_owner": "plot_analysis::ActiveModel insert",
            "quality_metrics_owner": "build_chapter_analysis_quality_metrics_payload",
            "memory_refresh_owner": "replace_analysis_memories_after_persist",
            "foreshadow_sync_owner": "sync_analysis_foreshadows_after_persist",
            "character_state_sync_owner": "sync_analysis_character_states_after_persist",
            "organization_state_sync_owner": "sync_analysis_organization_states_after_persist",
            "task_completion_owner": "apply_analysis_task_state_by_id(... Completed ...)"
        },
        "validation_boundary": [
            "cargo test chapter_analysis_runtime_service",
            "cargo check"
        ],
        "rollback_boundary": {
            "python_source_map_retained": true,
            "same_round_python_edit_required": false
        }
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, EntityTrait,
        PaginatorTrait, Schema, Set,
    };
    use serde_json::json;

    use super::persist_chapter_analysis_result;
    use crate::models::{analysis_task, chapter, plot_analysis, story_memory};
    use crate::services::chapter_analysis_service::AnalysisTaskStage;
    use crate::services::chapter_content_digest_service::chapter_content_digest;
    use crate::services::chapter_generation_history_persistence_service::SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR;

    const CHAPTER_ID: &str = "chapter-analysis-fence";
    const PROJECT_ID: &str = "project-analysis-fence";
    const TASK_ID: &str = "task-analysis-fence";
    const MEMORY_ID: &str = "memory-analysis-fence";
    const USER_ID: &str = "user-analysis-fence";
    const INITIAL_CONTENT: &str = "分析启动时的章节正文";

    fn test_now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 8, 10)
            .expect("valid date")
            .and_hms_opt(11, 0, 0)
            .expect("valid time")
    }

    async fn setup_persistence_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect analysis persistence SQLite memory database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        for statement in [
            builder.build(&schema.create_table_from_entity(chapter::Entity)),
            builder.build(&schema.create_table_from_entity(plot_analysis::Entity)),
            builder.build(&schema.create_table_from_entity(story_memory::Entity)),
            builder.build(&schema.create_table_from_entity(analysis_task::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create analysis persistence table");
        }
        db
    }

    async fn seed_persistence_context(
        db: &DatabaseConnection,
        task_status: &str,
    ) -> chapter::Model {
        let now = test_now();
        let saved_chapter = chapter::ActiveModel {
            id: Set(CHAPTER_ID.to_string()),
            project_id: Set(PROJECT_ID.to_string()),
            chapter_number: Set(1),
            title: Set("第一章".to_string()),
            content: Set(Some(INITIAL_CONTENT.to_string())),
            summary: Set(None),
            word_count: Set(INITIAL_CONTENT.chars().count() as i32),
            status: Set("completed".to_string()),
            outline_id: Set(None),
            sub_index: Set(0),
            expansion_plan: Set(None),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        }
        .insert(db)
        .await
        .expect("insert source chapter");

        analysis_task::ActiveModel {
            id: Set(TASK_ID.to_string()),
            chapter_id: Set(CHAPTER_ID.to_string()),
            user_id: Set(USER_ID.to_string()),
            project_id: Set(PROJECT_ID.to_string()),
            status: Set(task_status.to_string()),
            progress: Set(10),
            error_message: Set(if task_status == "failed" {
                Some("timeout".to_string())
            } else {
                None
            }),
            created_at: Set(Some(now)),
            started_at: Set(Some(now)),
            completed_at: Set(if task_status == "running" {
                None
            } else {
                Some(now)
            }),
        }
        .insert(db)
        .await
        .expect("insert analysis task");

        story_memory::ActiveModel {
            id: Set(MEMORY_ID.to_string()),
            project_id: Set(PROJECT_ID.to_string()),
            chapter_id: Set(Some(CHAPTER_ID.to_string())),
            memory_type: Set("chapter_summary".to_string()),
            title: Set(Some("旧记忆".to_string())),
            content: Set("必须保留的旧记忆".to_string()),
            full_context: Set(None),
            related_characters: Set(None),
            related_locations: Set(None),
            tags: Set(None),
            importance_score: Set(Some(0.5)),
            story_timeline: Set(1),
            chapter_position: Set(0),
            text_length: Set(0),
            is_foreshadow: Set(0),
            foreshadow_resolved_at: Set(None),
            foreshadow_strength: Set(None),
            vector_id: Set(None),
            embedding_model: Set(None),
            created_at: Set(Some(now)),
            updated_at: Set(Some(now)),
        }
        .insert(db)
        .await
        .expect("insert existing memory");

        saved_chapter
    }

    async fn assert_no_analysis_side_effects(db: &DatabaseConnection, expected_task_status: &str) {
        assert_eq!(
            plot_analysis::Entity::find()
                .count(db)
                .await
                .expect("count plot analyses"),
            0
        );
        assert_eq!(
            story_memory::Entity::find_by_id(MEMORY_ID)
                .one(db)
                .await
                .expect("load existing memory")
                .expect("existing memory must remain")
                .content,
            "必须保留的旧记忆"
        );
        assert_eq!(
            analysis_task::Entity::find_by_id(TASK_ID)
                .one(db)
                .await
                .expect("load analysis task")
                .expect("analysis task exists")
                .status,
            expected_task_status
        );
    }

    #[tokio::test]
    async fn should_build_analysis_from_current_chapter_metadata_after_content_fence() {
        let db = setup_persistence_db().await;
        let source_chapter = seed_persistence_context(&db, "running").await;
        let expected_digest = chapter_content_digest(INITIAL_CONTENT);
        let mut changed: chapter::ActiveModel = source_chapter.clone().into();
        changed.word_count = Set(99);
        changed
            .update(&db)
            .await
            .expect("update current chapter metadata");

        persist_chapter_analysis_result(
            &db,
            USER_ID,
            &source_chapter,
            TASK_ID,
            &expected_digest,
            &json!({}),
        )
        .await
        .expect("analysis should use the current chapter snapshot");

        let analysis = plot_analysis::Entity::find()
            .one(&db)
            .await
            .expect("load persisted analysis")
            .expect("analysis exists");
        assert_eq!(analysis.word_count, Some(99));
        assert_eq!(
            analysis.source_content_digest.as_deref(),
            Some(expected_digest.as_str())
        );
    }

    #[tokio::test]
    async fn should_reject_stale_chapter_content_before_analysis_writes() {
        let db = setup_persistence_db().await;
        let source_chapter = seed_persistence_context(&db, "running").await;
        let expected_digest = chapter_content_digest(INITIAL_CONTENT);
        let mut changed: chapter::ActiveModel = source_chapter.clone().into();
        changed.content = Set(Some("Provider 执行期间被修改的正文".to_string()));
        changed.update(&db).await.expect("update chapter content");

        let error = persist_chapter_analysis_result(
            &db,
            USER_ID,
            &source_chapter,
            TASK_ID,
            &expected_digest,
            &json!({}),
        )
        .await
        .expect_err("stale chapter analysis must be rejected");

        assert_eq!(error, SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR);
        assert_no_analysis_side_effects(&db, "running").await;
    }

    #[tokio::test]
    async fn should_rollback_late_analysis_for_terminal_tasks() {
        for terminal_status in ["failed", "cancelled"] {
            let db = setup_persistence_db().await;
            let source_chapter = seed_persistence_context(&db, terminal_status).await;
            let expected_digest = chapter_content_digest(INITIAL_CONTENT);

            let error = persist_chapter_analysis_result(
                &db,
                USER_ID,
                &source_chapter,
                TASK_ID,
                &expected_digest,
                &json!({}),
            )
            .await
            .expect_err("terminal task must reject late analysis");

            assert_eq!(error, AnalysisTaskStage::STATE_CHANGED_ERROR);
            assert_no_analysis_side_effects(&db, terminal_status).await;
        }
    }
}
