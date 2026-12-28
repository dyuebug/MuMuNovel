//! 两种草稿各自准备正文和历史，提交时必须复核本次请求读取的章节。
use super::history::{
    auto_revision_apply_history_payload, auto_revision_draft_apply_history_model,
    candidate_draft_apply_history_model, candidate_draft_generated_content_payload,
    load_latest_reviser_history,
};
use super::source::{
    extract_candidate_draft_full_content, format_datetime, is_draft_stale,
    load_candidate_draft_attempt, python_truthy_scalar_text,
};
use crate::models::{chapter, chapter_draft_attempt, generation_history};
use crate::services::chapters::analysis::analyze::{AutoRevisionDraftError, CandidateDraftError};
use crate::services::chapters::generation::history_persistence::{
    chapter_snapshot_condition, persist_applied_chapter_content, AppliedChapterPersistenceContext,
    AppliedChapterPersistenceError,
};
use crate::services::chapters::narrative_cleaner::{
    contains_chapter_workflow_meta_text, sanitize_generated_narrative_text,
};
use chrono::Utc;
use sea_orm::{DatabaseConnection, TransactionTrait};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ApplyDraftWordCounts {
    old_word_count: i32,
    new_word_count: i32,
    new_word_count_usize: usize,
}

fn sanitize_apply_draft_text<E>(
    raw_text: &str,
    empty_error: E,
    workflow_meta_error: E,
) -> Result<String, E> {
    let (cleaned_text, _) = sanitize_generated_narrative_text(raw_text);
    if cleaned_text.trim().is_empty() {
        return Err(empty_error);
    }
    if contains_chapter_workflow_meta_text(&cleaned_text) {
        return Err(workflow_meta_error);
    }
    Ok(cleaned_text)
}

fn prepare_candidate_draft_apply_text(
    draft_attempt: &chapter_draft_attempt::Model,
) -> Result<String, CandidateDraftError> {
    let (candidate_content_raw, has_full_content) =
        extract_candidate_draft_full_content(draft_attempt);
    if !has_full_content || candidate_content_raw.trim().is_empty() {
        return Err(CandidateDraftError::PreviewOnly);
    }

    sanitize_apply_draft_text(
        &candidate_content_raw,
        CandidateDraftError::EmptyContent,
        CandidateDraftError::WorkflowMetaText,
    )
}

fn prepare_auto_revision_draft_apply_text(
    reviser_result: &Value,
) -> Result<String, AutoRevisionDraftError> {
    let revised_text_raw = reviser_result
        .get("revised_text")
        .and_then(python_truthy_scalar_text)
        .unwrap_or_default();

    sanitize_apply_draft_text(
        &revised_text_raw,
        AutoRevisionDraftError::EmptyContent,
        AutoRevisionDraftError::WorkflowMetaText,
    )
}

fn validate_apply_draft_staleness<E>(
    chapter_updated_at: Option<chrono::NaiveDateTime>,
    draft_created_at: Option<chrono::NaiveDateTime>,
    allow_stale: bool,
    stale_error: E,
) -> Result<bool, E> {
    let stale = is_draft_stale(chapter_updated_at, draft_created_at);
    if stale && !allow_stale {
        return Err(stale_error);
    }
    Ok(stale)
}

fn apply_draft_word_counts(previous_word_count: i32, new_text: &str) -> ApplyDraftWordCounts {
    let new_word_count_usize = new_text.chars().count();
    ApplyDraftWordCounts {
        old_word_count: previous_word_count.max(0),
        new_word_count: new_word_count_usize as i32,
        new_word_count_usize,
    }
}

fn candidate_draft_apply_response_payload(
    chapter_id: &str,
    new_word_count: i32,
    old_word_count: i32,
    draft_attempt_id: &str,
    draft_created_at: Option<chrono::NaiveDateTime>,
    stale: bool,
) -> Value {
    serde_json::json!({
        "success": true,
        "chapter_id": chapter_id,
        "word_count": new_word_count,
        "old_word_count": old_word_count,
        "draft_attempt_id": draft_attempt_id,
        "draft_created_at": format_datetime(draft_created_at),
        "stale_applied": stale,
        "message": "候选草稿已恢复到章节正文",
    })
}

fn auto_revision_draft_apply_response_payload(
    chapter_id: &str,
    new_word_count: i32,
    old_word_count: i32,
    draft_history_id: &str,
    draft_created_at: Option<chrono::NaiveDateTime>,
    stale: bool,
) -> Value {
    serde_json::json!({
        "success": true,
        "chapter_id": chapter_id,
        "word_count": new_word_count,
        "old_word_count": old_word_count,
        "draft_history_id": draft_history_id,
        "draft_created_at": format_datetime(draft_created_at),
        "stale_applied": stale,
        "message": "自动修订草稿已应用到章节正文",
    })
}

pub(crate) async fn apply_candidate_draft_payload(
    db: &DatabaseConnection,
    chapter: &chapter::Model,
    attempt_id: Option<&str>,
    allow_stale: bool,
) -> Result<Value, CandidateDraftError> {
    let draft_attempt = load_candidate_draft_attempt(db, &chapter.id, attempt_id)
        .await
        .map_err(|error| CandidateDraftError::Internal(error.to_string()))?;
    let draft_attempt = draft_attempt.ok_or(CandidateDraftError::NotFound)?;

    let candidate_content = prepare_candidate_draft_apply_text(&draft_attempt)?;
    let stale = validate_apply_draft_staleness(
        chapter.updated_at,
        draft_attempt.created_at,
        allow_stale,
        CandidateDraftError::Stale,
    )?;

    let generated_content = candidate_draft_generated_content_payload(
        &candidate_content,
        draft_attempt.quality_metrics.clone(),
    );

    let now = Utc::now().naive_utc();
    let word_counts = apply_draft_word_counts(chapter.word_count, &candidate_content);
    let history = candidate_draft_apply_history_model(
        uuid::Uuid::new_v4().to_string(),
        chapter,
        generated_content,
        now,
    );
    commit_draft(db, chapter, &candidate_content, &word_counts, history, now)
        .await
        .map_err(|error| match error {
            AppliedChapterPersistenceError::BusinessDataChanged => CandidateDraftError::Stale,
            AppliedChapterPersistenceError::Database(error) => {
                CandidateDraftError::Internal(error.to_string())
            }
        })?;

    Ok(candidate_draft_apply_response_payload(
        &chapter.id,
        word_counts.new_word_count,
        word_counts.old_word_count,
        &draft_attempt.id,
        draft_attempt.created_at,
        stale,
    ))
}

pub(crate) async fn apply_auto_revision_draft_payload(
    db: &DatabaseConnection,
    chapter: &chapter::Model,
    history_id: Option<&str>,
    allow_stale: bool,
) -> Result<Value, AutoRevisionDraftError> {
    let reviser_loaded = load_latest_reviser_history(db, &chapter.id, history_id)
        .await
        .map_err(|error| AutoRevisionDraftError::Internal(error.to_string()))?;
    let (reviser_history, reviser_result) =
        reviser_loaded.ok_or(AutoRevisionDraftError::NotFound)?;

    let revised_text = prepare_auto_revision_draft_apply_text(&reviser_result)?;
    let stale = validate_apply_draft_staleness(
        chapter.updated_at,
        reviser_history.created_at,
        allow_stale,
        AutoRevisionDraftError::Stale,
    )?;

    let word_counts = apply_draft_word_counts(chapter.word_count, &revised_text);
    let history_payload = auto_revision_apply_history_payload(
        &reviser_history,
        &reviser_result,
        chapter.word_count,
        word_counts.new_word_count_usize,
        stale,
        allow_stale,
        Some(Utc::now().naive_utc()),
    );
    let now = Utc::now().naive_utc();
    let history = auto_revision_draft_apply_history_model(
        uuid::Uuid::new_v4().to_string(),
        chapter,
        history_payload,
        now,
    );
    commit_draft(db, chapter, &revised_text, &word_counts, history, now)
        .await
        .map_err(|error| match error {
            AppliedChapterPersistenceError::BusinessDataChanged => AutoRevisionDraftError::Stale,
            AppliedChapterPersistenceError::Database(error) => {
                AutoRevisionDraftError::Internal(error.to_string())
            }
        })?;

    Ok(auto_revision_draft_apply_response_payload(
        &chapter.id,
        word_counts.new_word_count,
        word_counts.old_word_count,
        &reviser_history.id,
        reviser_history.created_at,
        stale,
    ))
}

async fn commit_draft(
    db: &DatabaseConnection,
    chapter: &chapter::Model,
    content: &str,
    counts: &ApplyDraftWordCounts,
    history: generation_history::ActiveModel,
    now: chrono::NaiveDateTime,
) -> Result<(), AppliedChapterPersistenceError> {
    use AppliedChapterPersistenceError::Database;
    let txn = db.begin().await.map_err(Database)?;
    persist_applied_chapter_content(
        &txn,
        AppliedChapterPersistenceContext {
            project_id: &chapter.project_id,
            chapter_id: &chapter.id,
            previous_word_count: counts.old_word_count,
            content,
            word_count: counts.new_word_count,
            status: &chapter.status,
            updated_at: now,
            // allow_stale 只授权选用旧草稿，不能绕过读取后发生的并发编辑。
            snapshot_condition: chapter_snapshot_condition(chapter),
            history,
        },
    )
    .await?;
    txn.commit().await.map_err(Database)
}
