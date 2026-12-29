use chrono::Utc;
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseConnection,
    EntityTrait, QueryFilter, QuerySelect, Set, TransactionTrait,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::{chapter, generation_history, plot_analysis};
use crate::services::chapters::analysis::analyze::{
    apply_analysis_task_state_by_id, AnalysisTaskClaim, AnalysisTaskIdentity, AnalysisTaskStage,
};
use crate::services::chapters::analysis::runtime::analysis_payload_owner::{
    build_chapter_analysis_quality_metrics_payload, build_chapter_analysis_report, json_f64,
    json_i32, rebuild_analysis_memory_vector_index, replace_analysis_memories_after_persist,
    sync_analysis_foreshadows_after_persist,
};
use crate::services::chapters::analysis::runtime::state_sync_owner::{
    sync_analysis_character_states_after_persist, sync_analysis_organization_states_after_persist,
};
use crate::services::chapters::batch_generation::runtime_state::{
    chapter_commit, upsert_batch_generation_runtime_snapshot,
};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::generation::history_persistence::SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR;
use crate::services::chapters::generation::{lock_owned_project, GenerationAttempt};
use crate::services::chapters::single_generation::result_lifecycle::{
    lifecycle_owner::update_history_quality_metrics,
    update_latest_generated_chapter_history_quality_metrics,
};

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
    committed_history: Option<generation_history::Model>,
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
        let content = chapter_model.content.as_deref().unwrap_or_default();
        match committed_history {
            Some(history) => {
                update_history_quality_metrics(db, history, content, quality_metrics_payload)
                    .await?
            }
            None => {
                update_latest_generated_chapter_history_quality_metrics(
                    db,
                    &chapter_model.id,
                    content,
                    quality_metrics_payload,
                )
                .await?
            }
        }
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
    claim: Option<AnalysisTaskClaim<'_>>,
    expected_persisted_content_digest: &str,
    payload: &Value,
    attempt: GenerationAttempt<'_>,
) -> Result<Value, String> {
    let txn = db.begin().await.map_err(|error| error.to_string())?;
    let (analysis_chapter_model, saved_analysis, derivatives) = write_chapter_analysis_result(
        &txn,
        user_id,
        chapter_model,
        claim,
        expected_persisted_content_digest,
        payload,
        attempt,
    )
    .await?;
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

// 事务内只写业务数据，向量索引由调用方在提交后刷新。
pub(in crate::services::chapters) async fn write_chapter_analysis_result(
    txn: &sea_orm::DatabaseTransaction,
    user_id: &str,
    chapter_model: &chapter::Model,
    claim: Option<AnalysisTaskClaim<'_>>,
    expected_persisted_content_digest: &str,
    payload: &Value,
    attempt: GenerationAttempt<'_>,
) -> Result<(chapter::Model, plot_analysis::Model, Value), String> {
    let now = Utc::now().naive_utc();
    let pending = match attempt {
        GenerationAttempt::Direct => None,
        GenerationAttempt::Single(run, _) => {
            if user_id != run.user_id {
                return Err(SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.into());
            }
            run.lock_chapter(txn, chapter_model).await?;
            None
        }
        GenerationAttempt::Batch(batch) => batch
            .analysis_commit(
                txn,
                user_id,
                chapter_model,
                claim.map_or("", |task| task.id),
            )
            .await?
            .map(|commit| (batch.task_id, commit)),
    };
    let changed = if pending.is_some() {
        chapter_commit::CHANGED
    } else {
        SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR
    };
    let current_chapter = chapter::Entity::find_by_id(&chapter_model.id)
        .filter(chapter::Column::ProjectId.eq(&chapter_model.project_id))
        .lock_exclusive()
        .one(txn)
        .await
        .map_err(|error| error.to_string())?
        .ok_or(changed)?;
    // analysis_commit 已核对模型输入与批次正文凭据。直接分析可能覆盖输入，仍须核对原库内摘要。
    if pending.is_some() && current_chapter.content != chapter_model.content {
        return Err(changed.into());
    }
    let current_content_digest =
        chapter_content_digest(current_chapter.content.as_deref().unwrap_or_default());
    if current_content_digest != expected_persisted_content_digest {
        return Err(changed.into());
    }

    let mut chapter_fence = chapter::Entity::update_many()
        .col_expr(
            chapter::Column::Content,
            Expr::value(current_chapter.content.clone()),
        )
        .filter(chapter::Column::Id.eq(&chapter_model.id))
        .filter(chapter::Column::ProjectId.eq(&chapter_model.project_id));
    chapter_fence = match current_chapter.content.as_ref() {
        Some(content) => chapter_fence.filter(chapter::Column::Content.eq(content)),
        None => chapter_fence.filter(chapter::Column::Content.is_null()),
    };
    if chapter_fence
        .exec(txn)
        .await
        .map_err(|error| error.to_string())?
        .rows_affected
        != 1
    {
        return Err(changed.into());
    }

    // 模型执行期间项目归属可能变化。直接分析没有任务行，也必须复核归属。
    if !lock_owned_project(txn, &chapter_model.project_id, user_id).await? {
        return Err(changed.into());
    }

    // 正文一致时保留事务内读到的最新章节元数据。
    let saved_analysis = build_plot_analysis_active_model(&current_chapter, payload, now)
        .insert(txn)
        .await
        .map_err(|error| error.to_string())?;
    let committed_history = match attempt {
        GenerationAttempt::Single(run, expected) => {
            run.link_analysis(txn, &current_chapter, &saved_analysis, expected, now)
                .await?
        }
        GenerationAttempt::Batch(_) => match &pending {
            Some((task_id, commit)) => {
                chapter_commit::verified_history(txn, task_id, &current_chapter, commit).await?
            }
            None => None,
        },
        GenerationAttempt::Direct => None,
    };
    let derivatives =
        synchronize_chapter_analysis_derivatives(txn, &current_chapter, payload, committed_history)
            .await?;

    if let Some(claim) = claim {
        let task = AnalysisTaskIdentity {
            task_id: claim.id,
            user_id,
            project_id: &chapter_model.project_id,
            chapter_id: &chapter_model.id,
        };
        let completed = apply_analysis_task_state_by_id(
            txn,
            task,
            AnalysisTaskStage::Completed(claim.started_at),
            None,
            now,
        )
        .await
        .map_err(|error| error.to_string())?;
        if completed.is_none() {
            return Err(AnalysisTaskStage::STATE_CHANGED_ERROR.to_string());
        }
    }
    if let Some((batch_id, mut commit)) = pending {
        commit["analysis"]["id"] = json!(saved_analysis.id);
        upsert_batch_generation_runtime_snapshot(
            txn,
            batch_id,
            json!({(chapter_commit::KEY):commit}),
        )
        .await?;
    }
    Ok((current_chapter, saved_analysis, derivatives))
}

pub(crate) fn build_chapter_analysis_persistence_owner_contract() -> Value {
    json!({
        "owner": "chapter_analysis_runtime_service::persistence_owner",
        "scope": "plot_analysis_record_persist_memory_refresh_foreshadow_sync_character_and_organization_state_sync_quality_history_patch_and_task_completion",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/analysis/runtime.rs",
            "backend-rs/src/services/chapters/analysis/runtime/persistence_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime/analysis_payload_owner.rs",
            "backend-rs/src/services/chapters/analysis/runtime/state_sync_owner.rs"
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

    use super::{persist_chapter_analysis_result, AnalysisTaskClaim};
    use crate::models::{analysis_task, chapter, plot_analysis, project, story_memory};
    use crate::services::chapters::analysis::analyze::AnalysisTaskStage;
    use crate::services::chapters::content_digest::chapter_content_digest;
    use crate::services::chapters::generation::history_persistence::SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR;
    use crate::services::chapters::generation::GenerationAttempt;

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

    fn claim() -> AnalysisTaskClaim<'static> {
        AnalysisTaskClaim {
            id: TASK_ID,
            started_at: test_now(),
        }
    }

    async fn setup_persistence_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect analysis persistence SQLite memory database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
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
        project::ActiveModel {
            id: Set(PROJECT_ID.into()),
            user_id: Set(USER_ID.into()),
            title: Set("测试".into()),
            target_words: Set(10000),
            current_words: Set(10),
            status: Set("active".into()),
            wizard_status: Set("completed".into()),
            wizard_step: Set(0),
            outline_mode: Set("one-to-one".into()),
            character_count: Set(0),
            created_at: Set(now),
            ..Default::default()
        }
        .insert(db)
        .await
        .unwrap();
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
            heartbeat_at: Set(None),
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
            Some(claim()),
            &expected_digest,
            &json!({}),
            GenerationAttempt::Direct,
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
    async fn single_analysis_rejects_edits_before_prompt_preparation() {
        use crate::services::chapters::analysis::analyze::CreateChapterAnalysisTaskError;
        use crate::services::chapters::analysis::runtime::analyze_generated_chapter_follow_up;
        use crate::services::chapters::generation::runtime::GeneratedChapterResult;
        use crate::services::chapters::single_generation::runtime_state::SingleGenerationRun;

        let db = setup_persistence_db().await;
        seed_persistence_context(&db, "running").await;
        let run = SingleGenerationRun {
            project_id: PROJECT_ID.into(),
            task_id: "single-before-analysis".into(),
            user_id: USER_ID.into(),
            chapter_id: CHAPTER_ID.into(),
            started_at: test_now(),
        };
        // 分析覆盖会 trim 输入，但实际写入和版本校验都必须用原文。
        let generated = GeneratedChapterResult {
            chapter_id: CHAPTER_ID.into(),
            content: format!(" {INITIAL_CONTENT} "),
            ..Default::default()
        };
        let result = analyze_generated_chapter_follow_up(
            &db,
            USER_ID,
            &generated,
            GenerationAttempt::Single(&run, None),
        )
        .await;
        assert!(
            matches!(&result, Err(CreateChapterAnalysisTaskError::Internal(error))
            if error == SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR),
            "{result:?}"
        );
        assert_no_analysis_side_effects(&db, "running").await;
    }

    #[tokio::test]
    async fn single_analysis_rechecks_run_even_when_content_is_unchanged() {
        use crate::models::batch_generation_task;
        use crate::services::chapters::single_generation::runtime_state::SingleGenerationRun;

        let db = setup_persistence_db().await;
        crate::services::chapters::test_support::create_task_tables(&db).await;
        let chapter = seed_persistence_context(&db, "running").await;
        let run = SingleGenerationRun {
            project_id: PROJECT_ID.into(),
            task_id: "single-analysis".into(),
            user_id: USER_ID.into(),
            chapter_id: CHAPTER_ID.into(),
            started_at: test_now(),
        };
        let task = batch_generation_task::ActiveModel {
            id: Set(run.task_id.clone()),
            project_id: Set(PROJECT_ID.into()),
            user_id: Set(USER_ID.into()),
            start_chapter_number: Set(1),
            chapter_count: Set(1),
            chapter_ids: Set(json!([CHAPTER_ID])),
            target_word_count: Set(2000),
            enable_analysis: Set(true),
            status: Set("cancelled".into()),
            total_chapters: Set(1),
            completed_chapters: Set(0),
            failed_chapters: Set(json!([])),
            current_chapter_id: Set(Some(CHAPTER_ID.into())),
            current_retry_count: Set(0),
            max_retries: Set(3),
            started_at: Set(Some(run.started_at)),
            ..Default::default()
        }
        .insert(&db)
        .await
        .unwrap();
        let digest = chapter_content_digest(INITIAL_CONTENT);
        let payload = json!({});
        let save = |run| {
            persist_chapter_analysis_result(
                &db,
                USER_ID,
                &chapter,
                None,
                &digest,
                &payload,
                GenerationAttempt::Single(run, None),
            )
        };
        assert_eq!(save(&run).await.unwrap_err(), SingleGenerationRun::STALE);
        assert_no_analysis_side_effects(&db, "running").await;
        let mut next: batch_generation_task::ActiveModel = task.into();
        next.status = Set("running".into());
        next.started_at = Set(Some(run.started_at + chrono::Duration::seconds(1)));
        let resumed = next.update(&db).await.unwrap();
        assert_eq!(save(&run).await.unwrap_err(), SingleGenerationRun::STALE);
        assert_no_analysis_side_effects(&db, "running").await;
        let current = SingleGenerationRun {
            started_at: resumed.started_at.unwrap(),
            ..run.clone()
        };
        save(&current).await.unwrap();
        assert_eq!(plot_analysis::Entity::find().count(&db).await.unwrap(), 1);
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
            Some(claim()),
            &expected_digest,
            &json!({}),
            GenerationAttempt::Direct,
        )
        .await
        .expect_err("stale chapter analysis must be rejected");

        assert_eq!(error, SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR);
        assert_no_analysis_side_effects(&db, "running").await;
    }

    #[tokio::test]
    async fn rejected_analysis_result_for_unrelated_task_preserves_derivatives() {
        for field in ["user_id", "project_id", "chapter_id", "started_at"] {
            let db = setup_persistence_db().await;
            let source = seed_persistence_context(&db, "running").await;
            let mut task: analysis_task::ActiveModel = analysis_task::Entity::find_by_id(TASK_ID)
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .into();
            match field {
                "user_id" => task.user_id = Set("other".into()),
                "project_id" => task.project_id = Set("other".into()),
                "started_at" => {
                    task.started_at = Set(Some(test_now() + chrono::Duration::seconds(1)))
                }
                _ => task.chapter_id = Set("other".into()),
            }
            let before = task.update(&db).await.unwrap();
            let result = persist_chapter_analysis_result(
                &db,
                USER_ID,
                &source,
                Some(claim()),
                &chapter_content_digest(INITIAL_CONTENT),
                &json!({}),
                GenerationAttempt::Direct,
            )
            .await;
            assert_eq!(
                result.unwrap_err(),
                AnalysisTaskStage::STATE_CHANGED_ERROR,
                "{field}"
            );
            assert_no_analysis_side_effects(&db, "running").await;
            assert_eq!(
                analysis_task::Entity::find_by_id(TASK_ID)
                    .one(&db)
                    .await
                    .unwrap(),
                Some(before)
            );
        }
    }

    #[tokio::test]
    async fn rejected_analysis_result_after_chapter_moves_even_without_task() {
        let db = setup_persistence_db().await;
        let source = seed_persistence_context(&db, "running").await;
        let mut moved: chapter::ActiveModel = source.clone().into();
        moved.project_id = Set("other".into());
        moved.update(&db).await.unwrap();
        for task in [None, Some(claim())] {
            let result = persist_chapter_analysis_result(
                &db,
                USER_ID,
                &source,
                task,
                &chapter_content_digest(INITIAL_CONTENT),
                &json!({}),
                GenerationAttempt::Direct,
            )
            .await;
            assert_eq!(
                result.unwrap_err(),
                SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR
            );
            assert_no_analysis_side_effects(&db, "running").await;
        }
    }

    #[tokio::test]
    async fn direct_analysis_rechecks_project_owner_without_completing_another_task() {
        let db = setup_persistence_db().await;
        let source = seed_persistence_context(&db, "running").await;
        let digest = chapter_content_digest(INITIAL_CONTENT);
        let mut project: project::ActiveModel = project::Entity::find_by_id(PROJECT_ID)
            .one(&db)
            .await
            .unwrap()
            .unwrap()
            .into();
        project.user_id = Set("new-owner".into());
        project.update(&db).await.unwrap();
        for task in [None, Some(claim())] {
            let error = persist_chapter_analysis_result(
                &db,
                USER_ID,
                &source,
                task,
                &digest,
                &json!({}),
                GenerationAttempt::Direct,
            )
            .await
            .unwrap_err();
            assert_eq!(error, SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR);
            assert_no_analysis_side_effects(&db, "running").await;
        }
        persist_chapter_analysis_result(
            &db,
            "new-owner",
            &source,
            None,
            &digest,
            &json!({}),
            GenerationAttempt::Direct,
        )
        .await
        .unwrap();
        assert_eq!(plot_analysis::Entity::find().count(&db).await.unwrap(), 1);
        assert_eq!(
            analysis_task::Entity::find_by_id(TASK_ID)
                .one(&db)
                .await
                .unwrap()
                .unwrap()
                .status,
            "running"
        );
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
                Some(claim()),
                &expected_digest,
                &json!({}),
                GenerationAttempt::Direct,
            )
            .await
            .expect_err("terminal task must reject late analysis");

            assert_eq!(error, AnalysisTaskStage::STATE_CHANGED_ERROR);
            assert_no_analysis_side_effects(&db, terminal_status).await;
        }
    }
}
