use crate::services::chapters::generation::GenerationAttempt;
use chrono::{NaiveDateTime, Utc};
use sea_orm::{
    sea_query::Expr, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseConnection,
    DbErr, EntityTrait, QueryFilter, Set, TransactionTrait,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::{chapter, chapter_draft_attempt, generation_history};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::crud::adjust_project_current_words;
use crate::services::chapters::generation::history_payload::build_generated_chapter_history_payload_with_quality_metrics;
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::single_generation::result_lifecycle::{
    single_generation_candidate_draft_lifecycle_view, SingleGenerationCandidateDraftLifecycleView,
    CHAPTER_GENERATION_HISTORY_MODEL,
};
use crate::services::generation::contract::{
    merge_generation_contract_history_summary, GenerationContractSnapshotV1,
};
use crate::services::generation::execution_audit::{
    merge_generation_execution_audit, GenerationExecutionAuditV1,
};

pub(crate) const SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR: &str =
    "chapter_business_data_changed";

pub(crate) fn build_chapter_generation_history_persistence_owner_contract() -> Value {
    json!({
        "owner": "chapter_generation_history_persistence_service",
        "scope": "shared_applied_chapter_content_persistence_generated_history_model_construction_single_generation_transaction_and_candidate_draft_attempt_insert",
        "python_source_map": [
            "backend/migrator_app/models/generation_history.py",
            "backend/migrator_app/models/chapter_draft_attempt.py"
        ],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/generation/history_persistence.rs",
            "backend-rs/src/services/chapters/generation/history_persistence/persistence_owner.rs",
            "backend-rs/src/services/chapters/generation/runtime.rs",
            "backend-rs/src/services/chapters/generation/history_payload.rs"
        ],
        "behavior_contract": {
            "entrypoints": [
                "build_generated_history_active_model",
                "build_single_generation_candidate_draft_attempt_active_model",
                "persist_single_generation_candidate_draft_attempt",
                "persist_single_generation_generated_result",
                "persist_applied_chapter_content"
            ],
            "persistence_steps": [
                "chapter_update_when_content_applied_or_provisional_draft_saved",
                "candidate_draft_attempt_insert_when_content_not_applied",
                "generation_history_insert",
                "single_transaction_commit",
                "applied_chapter_content_update_project_words_and_history_share_one_helper"
            ],
            "history_model": CHAPTER_GENERATION_HISTORY_MODEL
        },
        "active_consumers": [
            "chapter_generation_runtime_service",
            "novel_autopilot.chapter_repository",
            "novel_autopilot.chapter_repair_repository",
            "novel_autopilot.book_polish_repository"
        ],
        "source_map_closeout_status": {
            "default_python_module_consumers": [
                "backend/tests/test_support/database_test_support.py"
            ],
            "dedicated_python_regression_surfaces": [
                "backend/tests/test_api/test_chapters.py",
                "backend/tests/test_api/test_chapters_batch_generation.py",
                "backend/tests/test_api/test_chapters_stream_routes.py"
            ],
            "shared_test_support_consumers": [
                "backend/tests/test_support/chapter_generation_history_test_support.py",
                "backend/tests/test_support/batch_generation_retry_test_adapter.py"
            ],
            "physical_python_closeout_completed": true,
            "shared_schema_hold_status": {
                "generation_history_model": "shared_python_database_metadata_and_regression_reference",
                "chapter_draft_attempt_model": "shared_python_database_metadata_and_regression_reference",
                "default_python_module_consumers": [
                    "backend/tests/test_support/database_test_support.py"
                ],
                "physical_closeout_ready": false
            },
            "remaining_cutover_gate": "generation_history_and_chapter_draft_attempt_python_model_files_remain_shared_metadata_and_regression_references_only",
            "status": "rust_shared_applied_chapter_persistence_owner_with_python_shared_model_source_maps_only"
        },
        "validation_boundary": [
            "cargo test chapter_generation_runtime_service",
            "cargo test chapter_generation_history_persistence_service",
            "cargo check"
        ],
        "rollback_boundary": {
            "source_map_policy": "production_history_persistence_owner_is_rust_only_surviving_python_generation_history_and_chapter_draft_attempt_closeout_is_limited_to_shared_metadata_registration_and_regression_reference",
            "rollback_files": [
                "backend/migrator_app/models/generation_history.py",
                "backend/migrator_app/models/chapter_draft_attempt.py"
            ]
        }
    })
}

pub(crate) fn build_single_generation_candidate_draft_attempt_active_model(
    draft_attempt: &chapter_draft_attempt::Model,
) -> chapter_draft_attempt::ActiveModel {
    chapter_draft_attempt::ActiveModel {
        id: Set(draft_attempt.id.clone()),
        project_id: Set(draft_attempt.project_id.clone()),
        chapter_id: Set(draft_attempt.chapter_id.clone()),
        batch_task_id: Set(draft_attempt.batch_task_id.clone()),
        source: Set(draft_attempt.source.clone()),
        attempt_state: Set(draft_attempt.attempt_state.clone()),
        quality_gate_action: Set(draft_attempt.quality_gate_action.clone()),
        quality_gate_decision: Set(draft_attempt.quality_gate_decision.clone()),
        word_count: Set(draft_attempt.word_count),
        summary_preview: Set(draft_attempt.summary_preview.clone()),
        content_preview: Set(draft_attempt.content_preview.clone()),
        quality_metrics: Set(draft_attempt.quality_metrics.clone()),
        repair_payload: Set(draft_attempt.repair_payload.clone()),
        created_at: Set(draft_attempt.created_at),
    }
}

pub(crate) async fn persist_single_generation_candidate_draft_attempt(
    db: &DatabaseConnection,
    draft_lifecycle_view: SingleGenerationCandidateDraftLifecycleView,
) -> Result<Value, String> {
    let draft_attempt = draft_lifecycle_view.draft_attempt;
    let draft_summary = draft_lifecycle_view.candidate_draft_payload;

    build_single_generation_candidate_draft_attempt_active_model(&draft_attempt)
        .insert(db)
        .await
        .map_err(|error| error.to_string())?;

    Ok(draft_summary)
}

/// 单章和批量都只接受同一次正文提交的历史。时间使用数据库回读值，兼容两种数据库的精度。
pub(crate) fn validated_generation_payload(
    chapter: &chapter::Model,
    history: &generation_history::Model,
    commit: &Value,
) -> Option<Value> {
    if history.project_id != chapter.project_id
        || history.chapter_id.as_deref() != Some(chapter.id.as_str())
        || history.model.as_deref() != Some(CHAPTER_GENERATION_HISTORY_MODEL)
        || history.created_at.is_none()
        || history.created_at != chapter.updated_at
    {
        return None;
    }

    let content = chapter.content.as_deref()?;
    let payload: Value = serde_json::from_str(history.generated_content.as_deref()?).ok()?;
    let applied = payload["content_applied"].as_bool()?;
    if commit["chapter_id"] != chapter.id
        || commit["digest"] != chapter_content_digest(content)
        || payload["content"] != content
        || commit["applied"] != applied
    {
        return None;
    }
    if !matches!(
        commit.get("quality_gate_action")?,
        Value::String(_) | Value::Null
    ) {
        return None;
    }
    payload["attempt_state"].as_str()?;
    Some(payload)
}

fn build_generated_history_payload_base(
    result: &GeneratedChapterResult,
    created_at: NaiveDateTime,
) -> Value {
    build_generated_chapter_history_payload_with_quality_metrics(
        &result.content,
        result.quality_metrics.as_ref(),
        result.candidate_gateway_metadata.as_ref(),
        result.content_applied,
        Some(&result.attempt_state),
        created_at,
    )
}

#[cfg(test)]
pub(crate) fn build_generated_history_payload(
    result: &GeneratedChapterResult,
    created_at: NaiveDateTime,
) -> Value {
    build_generated_history_payload_base(result, created_at)
}

fn build_generated_history_payload_with_contract_and_audit(
    result: &GeneratedChapterResult,
    generation_contract_snapshot: Option<&GenerationContractSnapshotV1>,
    generation_execution_audit: Option<&GenerationExecutionAuditV1>,
    created_at: NaiveDateTime,
) -> Result<Value, String> {
    let mut payload = build_generated_history_payload_base(result, created_at);
    if let Some(snapshot) = generation_contract_snapshot {
        merge_generation_contract_history_summary(&mut payload, snapshot)
            .map_err(|error| error.to_string())?;
    }
    if let Some(audit) = generation_execution_audit {
        merge_generation_execution_audit(&mut payload, audit).map_err(|error| error.to_string())?;
    }
    Ok(payload)
}

fn build_generated_history_active_model(
    chapter_model: &chapter::Model,
    prompt: String,
    result: &GeneratedChapterResult,
    generation_contract_snapshot: Option<&GenerationContractSnapshotV1>,
    generation_execution_audit: Option<&GenerationExecutionAuditV1>,
    created_at: NaiveDateTime,
) -> Result<generation_history::ActiveModel, String> {
    let generated_content = build_generated_history_payload_with_contract_and_audit(
        result,
        generation_contract_snapshot,
        generation_execution_audit,
        created_at,
    )?;
    Ok(generation_history::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        project_id: Set(chapter_model.project_id.clone()),
        chapter_id: Set(Some(chapter_model.id.clone())),
        prompt: Set(Some(prompt)),
        generated_content: Set(Some(generated_content.to_string())),
        model: Set(Some(CHAPTER_GENERATION_HISTORY_MODEL.to_string())),
        tokens_used: Set(None),
        generation_time: Set(None),
        created_at: Set(Some(created_at)),
    })
}

pub(crate) struct AppliedChapterGenerationHistoryContext<'a> {
    pub(crate) project_id: &'a str,
    pub(crate) chapter_id: &'a str,
    pub(crate) chapter_number: i32,
    pub(crate) chapter_title: &'a str,
    pub(crate) content: &'a str,
    pub(crate) quality_metrics: Option<&'a Value>,
    pub(crate) source: &'a str,
    pub(crate) created_at: NaiveDateTime,
}

pub(crate) struct AppliedChapterPersistenceContext<'a> {
    pub(crate) project_id: &'a str,
    pub(crate) chapter_id: &'a str,
    pub(crate) previous_word_count: i32,
    pub(crate) content: &'a str,
    pub(crate) word_count: i32,
    pub(crate) status: &'a str,
    pub(crate) updated_at: NaiveDateTime,
    pub(crate) snapshot_condition: Condition,
    pub(crate) history: generation_history::ActiveModel,
}

pub(crate) enum AppliedChapterPersistenceError {
    BusinessDataChanged,
    Database(DbErr),
}

pub(crate) async fn persist_applied_chapter_content<C>(
    db: &C,
    context: AppliedChapterPersistenceContext<'_>,
) -> Result<(), AppliedChapterPersistenceError>
where
    C: ConnectionTrait,
{
    let AppliedChapterPersistenceContext {
        project_id,
        chapter_id,
        previous_word_count,
        content,
        word_count,
        status,
        updated_at,
        snapshot_condition,
        history,
    } = context;

    let chapter_update = chapter::Entity::update_many()
        .col_expr(
            chapter::Column::Content,
            Expr::value(Some(content.to_string())),
        )
        .col_expr(chapter::Column::WordCount, Expr::value(word_count))
        .col_expr(chapter::Column::Status, Expr::value(status.to_string()))
        .col_expr(chapter::Column::UpdatedAt, Expr::value(Some(updated_at)))
        .filter(chapter::Column::Id.eq(chapter_id))
        .filter(chapter::Column::ProjectId.eq(project_id))
        .filter(snapshot_condition)
        .exec(db)
        .await
        .map_err(AppliedChapterPersistenceError::Database)?;
    if chapter_update.rows_affected != 1 {
        return Err(AppliedChapterPersistenceError::BusinessDataChanged);
    }

    adjust_project_current_words(
        db,
        project_id,
        word_count.saturating_sub(previous_word_count),
        updated_at,
    )
    .await
    .map_err(AppliedChapterPersistenceError::Database)?;

    history
        .insert(db)
        .await
        .map_err(AppliedChapterPersistenceError::Database)?;
    Ok(())
}

pub(crate) fn build_applied_chapter_generation_history_active_model(
    context: AppliedChapterGenerationHistoryContext<'_>,
) -> generation_history::ActiveModel {
    let AppliedChapterGenerationHistoryContext {
        project_id,
        chapter_id,
        chapter_number,
        chapter_title,
        content,
        quality_metrics,
        source,
        created_at,
    } = context;
    let generated_content = build_generated_chapter_history_payload_with_quality_metrics(
        content,
        quality_metrics,
        None,
        true,
        Some("applied"),
        created_at,
    );

    generation_history::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        project_id: Set(project_id.to_string()),
        chapter_id: Set(Some(chapter_id.to_string())),
        prompt: Set(Some(format!(
            "{source}: chapter {chapter_number} {chapter_title}"
        ))),
        generated_content: Set(Some(generated_content.to_string())),
        model: Set(Some(CHAPTER_GENERATION_HISTORY_MODEL.to_string())),
        tokens_used: Set(None),
        generation_time: Set(None),
        created_at: Set(Some(created_at)),
    }
}

#[cfg(test)]
pub(crate) async fn persist_single_generation_generated_result(
    db: &DatabaseConnection,
    chapter_model: &chapter::Model,
    prompt: String,
    result: GeneratedChapterResult,
) -> Result<GeneratedChapterResult, String> {
    persist_single_generation_generated_result_with_contract_and_audit(
        db,
        chapter_model,
        prompt,
        result,
        None,
        None,
    )
    .await
}

#[cfg(test)]
pub(crate) async fn persist_single_generation_generated_result_with_contract_and_audit(
    db: &DatabaseConnection,
    chapter_model: &chapter::Model,
    prompt: String,
    result: GeneratedChapterResult,
    generation_contract_snapshot: Option<&GenerationContractSnapshotV1>,
    generation_execution_audit: Option<&GenerationExecutionAuditV1>,
) -> Result<GeneratedChapterResult, String> {
    persist_generation_attempt(
        db,
        chapter_model,
        prompt,
        result,
        generation_contract_snapshot,
        generation_execution_audit,
        GenerationAttempt::Direct,
    )
    .await
}

pub(crate) async fn persist_generation_attempt(
    db: &DatabaseConnection,
    chapter_model: &chapter::Model,
    prompt: String,
    mut result: GeneratedChapterResult,
    generation_contract_snapshot: Option<&GenerationContractSnapshotV1>,
    generation_execution_audit: Option<&GenerationExecutionAuditV1>,
    attempt: GenerationAttempt<'_>,
) -> Result<GeneratedChapterResult, String> {
    let now = Utc::now().naive_utc();
    let txn = db.begin().await.map_err(|error| error.to_string())?;
    match attempt {
        GenerationAttempt::Direct => {}
        GenerationAttempt::Batch(batch) => batch.guard(&txn, chapter_model).await?,
        GenerationAttempt::Single(run, _) => run.guard_generation(&txn, chapter_model).await?,
    }
    let previous_word_count = chapter_model.word_count.max(0);
    let should_persist_content = result.writes_chapter_content();

    let history = build_generated_history_active_model(
        chapter_model,
        prompt,
        &result,
        generation_contract_snapshot,
        generation_execution_audit,
        now,
    )?;
    let history_id = history.id.as_ref().clone();
    let deferred_history = if should_persist_content {
        persist_applied_chapter_content(
            &txn,
            AppliedChapterPersistenceContext {
                project_id: &chapter_model.project_id,
                chapter_id: &chapter_model.id,
                previous_word_count,
                content: &result.content,
                word_count: result.word_count,
                status: &result.chapter_status,
                updated_at: now,
                snapshot_condition: chapter_snapshot_condition(chapter_model),
                history,
            },
        )
        .await
        .map_err(|error| match error {
            AppliedChapterPersistenceError::BusinessDataChanged => {
                SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.to_string()
            }
            AppliedChapterPersistenceError::Database(error) => error.to_string(),
        })?;
        result.saved_word_count = result.word_count;
        None
    } else {
        // 仅保留候选时也需要锁定原章节，确保历史和候选均基于同一快照。
        let chapter_update = chapter::Entity::update_many()
            .col_expr(
                chapter::Column::UpdatedAt,
                Expr::col(chapter::Column::UpdatedAt).into(),
            )
            .filter(chapter::Column::Id.eq(&chapter_model.id))
            .filter(chapter::Column::ProjectId.eq(&chapter_model.project_id))
            .filter(chapter_snapshot_condition(chapter_model))
            .exec(&txn)
            .await
            .map_err(|error| error.to_string())?;
        if chapter_update.rows_affected != 1 {
            return Err(SINGLE_GENERATION_BUSINESS_DATA_CHANGED_ERROR.to_string());
        }
        result.saved_word_count = previous_word_count;
        Some(history)
    };

    if !result.content_applied {
        let draft_lifecycle_view = single_generation_candidate_draft_lifecycle_view(
            chapter_model,
            &result,
            chapter_model.content.as_deref().unwrap_or_default(),
            previous_word_count,
        );
        let draft_attempt = draft_lifecycle_view.draft_attempt;
        build_single_generation_candidate_draft_attempt_active_model(&draft_attempt)
            .insert(&txn)
            .await
            .map_err(|error| error.to_string())?;
        result.candidate_draft = Some(draft_lifecycle_view.candidate_draft_payload);
    }

    if let Some(history) = deferred_history {
        history
            .insert(&txn)
            .await
            .map_err(|error| error.to_string())?;
    }

    match attempt {
        GenerationAttempt::Batch(batch) => {
            batch
                .record(&txn, &chapter_model.project_id, &history_id, &result)
                .await?
        }
        GenerationAttempt::Single(run, _) if should_persist_content => {
            result.single_commit = Some(run.record_commit(&txn, &history_id, &result, now).await?);
        }
        _ => {}
    }
    txn.commit().await.map_err(|error| error.to_string())?;

    Ok(result)
}

pub(crate) fn chapter_snapshot_condition(chapter: &chapter::Model) -> Condition {
    let condition = Condition::all()
        .add(chapter::Column::ChapterNumber.eq(chapter.chapter_number))
        .add(chapter::Column::Title.eq(&chapter.title))
        .add(chapter::Column::WordCount.eq(chapter.word_count))
        .add(chapter::Column::Status.eq(&chapter.status))
        .add(chapter::Column::SubIndex.eq(chapter.sub_index))
        .add(chapter::Column::CreatedAt.eq(chapter.created_at));
    let condition = add_optional_string_condition(
        condition,
        chapter::Column::Content,
        chapter.content.as_deref(),
    );
    let condition = add_optional_string_condition(
        condition,
        chapter::Column::Summary,
        chapter.summary.as_deref(),
    );
    let condition = add_optional_string_condition(
        condition,
        chapter::Column::OutlineId,
        chapter.outline_id.as_deref(),
    );
    let condition = add_optional_string_condition(
        condition,
        chapter::Column::ExpansionPlan,
        chapter.expansion_plan.as_deref(),
    );
    match chapter.updated_at {
        Some(updated_at) => condition.add(chapter::Column::UpdatedAt.eq(updated_at)),
        None => condition.add(chapter::Column::UpdatedAt.is_null()),
    }
}

fn add_optional_string_condition(
    condition: Condition,
    column: chapter::Column,
    expected: Option<&str>,
) -> Condition {
    match expected {
        Some(value) => condition.add(column.eq(value)),
        None => condition.add(column.is_null()),
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, EntityTrait,
        Schema, Set,
    };
    use serde_json::{json, Value};

    use crate::{
        models::{chapter, chapter_draft_attempt, generation_history, project},
        services::chapters::generation::runtime::GeneratedChapterResult,
    };

    use super::{
        build_applied_chapter_generation_history_active_model,
        build_chapter_generation_history_persistence_owner_contract,
        persist_single_generation_generated_result, AppliedChapterGenerationHistoryContext,
    };

    const PROJECT_ID: &str = "single-generation-project";
    const CHAPTER_ID: &str = "single-generation-chapter";
    const INITIAL_CONTENT: &str = "existing chapter content";
    const INITIAL_WORD_COUNT: i32 = 8;

    fn test_time() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 8, 10)
            .expect("valid test date")
            .and_hms_opt(9, 0, 0)
            .expect("valid test time")
    }

    async fn setup_persistence_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect generation persistence test database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        for statement in [
            builder.build(&schema.create_table_from_entity(project::Entity)),
            builder.build(&schema.create_table_from_entity(chapter::Entity)),
            builder.build(&schema.create_table_from_entity(chapter_draft_attempt::Entity)),
            builder.build(&schema.create_table_from_entity(generation_history::Entity)),
        ] {
            db.execute(statement)
                .await
                .expect("create generation persistence test table");
        }
        db
    }

    async fn insert_project(db: &DatabaseConnection) {
        let now = test_time();
        project::ActiveModel {
            id: Set(PROJECT_ID.to_string()),
            user_id: Set("single-generation-owner".to_string()),
            title: Set("Single generation project".to_string()),
            target_words: Set(100_000),
            current_words: Set(INITIAL_WORD_COUNT),
            status: Set("writing".to_string()),
            wizard_status: Set("completed".to_string()),
            wizard_step: Set(4),
            outline_mode: Set("one-to-one".to_string()),
            character_count: Set(0),
            created_at: Set(now),
            updated_at: Set(Some(now)),
            ..Default::default()
        }
        .insert(db)
        .await
        .expect("insert generation persistence test project");
    }

    async fn insert_chapter(db: &DatabaseConnection) -> chapter::Model {
        let now = test_time();
        chapter::ActiveModel {
            id: Set(CHAPTER_ID.to_string()),
            project_id: Set(PROJECT_ID.to_string()),
            title: Set("Existing chapter".to_string()),
            chapter_number: Set(1),
            content: Set(Some(INITIAL_CONTENT.to_string())),
            summary: Set(Some("Existing summary".to_string())),
            word_count: Set(INITIAL_WORD_COUNT),
            status: Set("draft".to_string()),
            outline_id: Set(None),
            sub_index: Set(1),
            expansion_plan: Set(None),
            created_at: Set(now),
            updated_at: Set(Some(now)),
        }
        .insert(db)
        .await
        .expect("insert generation persistence test chapter")
    }

    fn generated_result(
        content_applied: bool,
        provisional_draft_saved: bool,
    ) -> GeneratedChapterResult {
        GeneratedChapterResult {
            chapter_id: CHAPTER_ID.to_string(),
            chapter_number: 1,
            title: "Existing chapter".to_string(),
            content: "new generated chapter content".to_string(),
            word_count: 21,
            chapter_status: "completed".to_string(),
            content_applied,
            provisional_draft_saved,
            attempt_state: if content_applied {
                "applied".to_string()
            } else {
                "waiting_human".to_string()
            },
            ..Default::default()
        }
    }

    async fn project_current_words(db: &DatabaseConnection) -> i32 {
        project::Entity::find_by_id(PROJECT_ID)
            .one(db)
            .await
            .expect("load generation persistence project")
            .expect("generation persistence project exists")
            .current_words
    }

    #[test]
    fn applied_history_context_maps_named_fields_without_changing_payload_shape() {
        let created_at = test_time();
        let quality_metrics = json!({
            "overall_score": 8.8,
            "quality_gate": { "decision": "accept" }
        });
        let history = build_applied_chapter_generation_history_active_model(
            AppliedChapterGenerationHistoryContext {
                project_id: PROJECT_ID,
                chapter_id: CHAPTER_ID,
                chapter_number: 2,
                chapter_title: "Named context",
                content: "applied content",
                quality_metrics: Some(&quality_metrics),
                source: "autopilot repair",
                created_at,
            },
        );

        assert_eq!(history.project_id.unwrap(), PROJECT_ID);
        assert_eq!(history.chapter_id.unwrap().as_deref(), Some(CHAPTER_ID));
        assert_eq!(
            history.prompt.unwrap().as_deref(),
            Some("autopilot repair: chapter 2 Named context")
        );
        assert_eq!(history.created_at.unwrap(), Some(created_at));

        let generated_content = history
            .generated_content
            .unwrap()
            .expect("applied history generated content");
        let payload = serde_json::from_str::<Value>(&generated_content)
            .expect("applied history payload must stay valid JSON");
        assert_eq!(payload["content"], "applied content");
        assert_eq!(payload["quality_metrics"], quality_metrics);
        assert_eq!(payload["content_applied"], true);
        assert_eq!(payload["attempt_state"], "applied");
    }

    #[tokio::test]
    async fn applied_single_generation_updates_chapter_and_project_words_together() {
        let db = setup_persistence_db().await;
        insert_project(&db).await;
        let chapter_before = insert_chapter(&db).await;

        let saved = persist_single_generation_generated_result(
            &db,
            &chapter_before,
            "generation prompt".to_string(),
            generated_result(true, false),
        )
        .await
        .expect("persist applied single generation");

        let chapter_after = chapter::Entity::find_by_id(CHAPTER_ID)
            .one(&db)
            .await
            .expect("reload generated chapter")
            .expect("generated chapter exists");
        assert_eq!(chapter_after.word_count, 21);
        assert_eq!(saved.saved_word_count, 21);
        assert_eq!(project_current_words(&db).await, 21);
    }

    #[tokio::test]
    async fn waiting_candidate_keeps_formal_chapter_and_project_words_unchanged() {
        let db = setup_persistence_db().await;
        insert_project(&db).await;
        let chapter_before = insert_chapter(&db).await;

        let saved = persist_single_generation_generated_result(
            &db,
            &chapter_before,
            "generation prompt".to_string(),
            generated_result(false, false),
        )
        .await
        .expect("persist waiting single-generation candidate");

        let chapter_after = chapter::Entity::find_by_id(CHAPTER_ID)
            .one(&db)
            .await
            .expect("reload chapter after waiting candidate")
            .expect("chapter exists after waiting candidate");
        assert_eq!(chapter_after.content.as_deref(), Some(INITIAL_CONTENT));
        assert_eq!(chapter_after.word_count, INITIAL_WORD_COUNT);
        assert_eq!(saved.saved_word_count, INITIAL_WORD_COUNT);
        assert_eq!(project_current_words(&db).await, INITIAL_WORD_COUNT);
    }

    #[tokio::test]
    async fn missing_project_rolls_back_formal_chapter_update_and_history() {
        let db = setup_persistence_db().await;
        let chapter_before = insert_chapter(&db).await;

        persist_single_generation_generated_result(
            &db,
            &chapter_before,
            "generation prompt".to_string(),
            generated_result(true, false),
        )
        .await
        .expect_err("missing project must reject formal chapter persistence");

        let chapter_after = chapter::Entity::find_by_id(CHAPTER_ID)
            .one(&db)
            .await
            .expect("reload rolled-back chapter")
            .expect("rolled-back chapter exists");
        assert_eq!(chapter_after.content.as_deref(), Some(INITIAL_CONTENT));
        assert_eq!(chapter_after.word_count, INITIAL_WORD_COUNT);
        assert!(generation_history::Entity::find()
            .all(&db)
            .await
            .expect("load rolled-back generation histories")
            .is_empty());
    }

    #[test]
    fn should_publish_history_persistence_owner_contract_with_shared_metadata_only_python_hold() {
        let contract = build_chapter_generation_history_persistence_owner_contract();

        assert_eq!(
            contract["owner"],
            "chapter_generation_history_persistence_service"
        );
        assert_eq!(
            contract["python_source_map"],
            json!([
                "backend/migrator_app/models/generation_history.py",
                "backend/migrator_app/models/chapter_draft_attempt.py"
            ])
        );
        assert_eq!(
            contract["source_map_closeout_status"]["default_python_module_consumers"],
            json!(["backend/tests/test_support/database_test_support.py"])
        );
        assert_eq!(
            contract["source_map_closeout_status"]["shared_test_support_consumers"],
            json!([
                "backend/tests/test_support/chapter_generation_history_test_support.py",
                "backend/tests/test_support/batch_generation_retry_test_adapter.py"
            ])
        );
        assert_eq!(
            contract["source_map_closeout_status"]["physical_python_closeout_completed"],
            json!(true)
        );
        assert_eq!(
            contract["source_map_closeout_status"]["shared_schema_hold_status"]
                ["generation_history_model"],
            "shared_python_database_metadata_and_regression_reference"
        );
        assert_eq!(
            contract["source_map_closeout_status"]["shared_schema_hold_status"]
                ["chapter_draft_attempt_model"],
            "shared_python_database_metadata_and_regression_reference"
        );
        assert_eq!(
            contract["source_map_closeout_status"]["remaining_cutover_gate"],
            "generation_history_and_chapter_draft_attempt_python_model_files_remain_shared_metadata_and_regression_references_only"
        );
        assert_eq!(
            contract["source_map_closeout_status"]["status"],
            "rust_shared_applied_chapter_persistence_owner_with_python_shared_model_source_maps_only"
        );
        assert_eq!(
            contract["rollback_boundary"]["source_map_policy"],
            "production_history_persistence_owner_is_rust_only_surviving_python_generation_history_and_chapter_draft_attempt_closeout_is_limited_to_shared_metadata_registration_and_regression_reference"
        );
    }
}
