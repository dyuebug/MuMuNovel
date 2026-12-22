//! 批量正文提交与分析之间的恢复点。只记录标识和摘要，正文仍以章节表为准。
use chrono::NaiveDateTime;
use sea_orm::{ConnectionTrait, EntityTrait, QuerySelect};
use serde_json::json;

use super::{load_chapter_generation_snapshot, upsert_batch_generation_runtime_snapshot};
use crate::models::{batch_generation_task, chapter};
use crate::services::chapter_content_digest_service::chapter_content_digest;
use crate::services::chapter_generation_runtime_service::GeneratedChapterResult;

pub(crate) const STALE: &str = "batch_chapter_attempt_superseded";
pub(crate) const KEY: &str = "batch_chapter_commit_v1";

pub(crate) struct ChapterAttempt<'a> {
    pub task_id: &'a str,
    pub user_id: &'a str,
    pub started_at: Option<NaiveDateTime>,
    pub completed: i32,
    pub retry: i32,
}

impl ChapterAttempt<'_> {
    pub async fn guard(
        &self,
        txn: &impl ConnectionTrait,
        chapter: &chapter::Model,
    ) -> Result<(), String> {
        let task = batch_generation_task::Entity::find_by_id(self.task_id)
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(STALE)?;
        if task.status != "running"
            || task.user_id != self.user_id
            || task.project_id != chapter.project_id
            || task.started_at != self.started_at
            || task.current_chapter_id.as_deref() != Some(chapter.id.as_str())
            || task.current_retry_count != self.retry
            || task.completed_chapters != self.completed
        {
            return Err(STALE.into());
        }
        if pending_commit(txn, self.task_id).await?.is_some() {
            return Err(STALE.into());
        }
        Ok(())
    }

    pub async fn record(
        &self,
        txn: &impl ConnectionTrait,
        result: &GeneratedChapterResult,
    ) -> Result<(), String> {
        if !result.content_applied && !result.provisional_draft_saved {
            return Ok(());
        }
        upsert_batch_generation_runtime_snapshot(
            txn,
            self.task_id,
            json!({
                (KEY): {
                    "chapter_id": result.chapter_id,
                    "digest": chapter_content_digest(&result.content),
                    "applied": result.content_applied,
                    "quality_gate_action": result.quality_gate_action,
                    "quality_metrics": result.quality_metrics,
                }
            }),
        )
        .await
    }
}

async fn pending_commit(
    db: &impl ConnectionTrait,
    task_id: &str,
) -> Result<Option<serde_json::Value>, String> {
    Ok(load_chapter_generation_snapshot(db, task_id)
        .await?
        .and_then(|s| s.workflow_runtime_state)
        .and_then(|mut state| state.get_mut(KEY).map(serde_json::Value::take))
        .filter(|value| !value.is_null()))
}

pub(crate) async fn restore(
    db: &impl ConnectionTrait,
    task_id: &str,
    chapter: &chapter::Model,
) -> Result<Option<GeneratedChapterResult>, String> {
    let Some(commit) = pending_commit(db, task_id).await? else {
        return Ok(None);
    };
    let applied = verify(&commit, chapter)?;
    let content = chapter.content.as_deref().ok_or(CHANGED)?;
    Ok(Some(GeneratedChapterResult {
        chapter_id: chapter.id.clone(),
        chapter_number: chapter.chapter_number,
        title: chapter.title.clone(),
        content: content.to_owned(),
        word_count: chapter.word_count,
        saved_word_count: chapter.word_count,
        chapter_status: chapter.status.clone(),
        content_applied: applied,
        provisional_draft_saved: !applied,
        quality_gate_action: commit["quality_gate_action"].as_str().map(str::to_owned),
        quality_metrics: commit
            .get("quality_metrics")
            .filter(|v| !v.is_null())
            .cloned(),
        ..Default::default()
    }))
}

pub(crate) const CHANGED: &str = "已提交的章节内容或检查点已变更，请检查正文后重新发起任务";

pub(crate) fn verify(commit: &serde_json::Value, chapter: &chapter::Model) -> Result<bool, String> {
    let content = chapter.content.as_deref().ok_or(CHANGED)?;
    if commit["chapter_id"] != chapter.id || commit["digest"] != chapter_content_digest(content) {
        return Err(CHANGED.into());
    }
    commit["applied"]
        .as_bool()
        .ok_or_else(|| CHANGED.to_string())
}

// 同一批次的所有步骤在驱动 future 内串行执行。取消/恢复命令在作用域外独立运行。
tokio::task_local! {
    pub(super) static RUN_STARTED_AT: NaiveDateTime;
}

pub(super) fn run_timestamp() -> Option<NaiveDateTime> {
    RUN_STARTED_AT.try_with(|time| *time).ok()
}

pub(super) fn matches_run(started_at: Option<NaiveDateTime>) -> bool {
    run_timestamp().is_none_or(|time| Some(time) == started_at)
}
