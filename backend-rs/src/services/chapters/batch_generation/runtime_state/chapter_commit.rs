//! 批量正文提交与分析之间的恢复点。只记录标识和摘要，正文仍以章节表为准。
use chrono::NaiveDateTime;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect,
    TransactionTrait,
};
use serde_json::json;

use super::{load_chapter_generation_snapshot, upsert_batch_generation_runtime_snapshot};
use crate::models::{batch_generation_snapshot, batch_generation_task, chapter};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::task_status::ChapterTaskStatus;

pub(crate) const STALE: &str = "batch_chapter_attempt_superseded";
pub(crate) const KEY: &str = "batch_chapter_commit_v1";

pub(crate) struct ChapterAttempt<'a> {
    pub task_id: &'a str,
    pub user_id: &'a str,
    pub chapter_id: &'a str,
    pub started_at: Option<NaiveDateTime>,
    pub completed: i32,
    pub retry: i32,
}

impl ChapterAttempt<'_> {
    pub(super) async fn begin_progress(
        &self,
        db: &impl TransactionTrait,
    ) -> Result<DatabaseTransaction, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        self.lock_current_task(&txn).await?;
        Ok(txn)
    }

    /// 正文和进度写入都要持有当前尝试的任务行锁，避免迟到事件覆盖后续重试。
    async fn lock_current_task(&self, txn: &impl ConnectionTrait) -> Result<String, String> {
        use batch_generation_task::Column;
        let (project_id, started_at) = batch_generation_task::Entity::find_by_id(self.task_id)
            .select_only()
            .columns([Column::ProjectId, Column::StartedAt])
            .filter(Column::Status.eq(ChapterTaskStatus::RUNNING))
            .filter(Column::UserId.eq(self.user_id))
            .filter(Column::CurrentChapterId.eq(self.chapter_id))
            .filter(Column::CompletedChapters.eq(self.completed))
            .filter(Column::CurrentRetryCount.eq(self.retry))
            .lock_exclusive()
            .into_tuple::<(String, Option<NaiveDateTime>)>()
            .one(txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(STALE)?;
        if started_at != self.started_at || !matches_run(started_at) {
            return Err(STALE.into());
        }
        Ok(project_id)
    }

    pub async fn guard(
        &self,
        txn: &impl ConnectionTrait,
        chapter: &chapter::Model,
    ) -> Result<(), String> {
        let project_id = self.lock_current_task(txn).await?;
        if project_id != chapter.project_id || self.chapter_id != chapter.id {
            return Err(STALE.into());
        }
        let snapshot = load_chapter_generation_snapshot(txn, self.task_id).await?;
        if pending_commit(snapshot.as_ref()).is_some() {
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

pub(crate) fn pending_commit(
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Option<&serde_json::Value> {
    snapshot?
        .workflow_runtime_state
        .as_ref()?
        .get(KEY)
        .filter(|value| !value.is_null())
}

/// 调用方已锁定任务。只有在同一事务锁定并核对正文后，才能清除待分析凭据。
pub(super) async fn verify_before_clear(
    txn: &impl ConnectionTrait,
    task: &batch_generation_task::Model,
    chapter_id: Option<&str>,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), String> {
    let Some(commit) = pending_commit(snapshot) else {
        return Ok(());
    };
    let id = chapter_id.ok_or(CHANGED)?;
    if task.current_chapter_id.as_deref() != Some(id) {
        return Err(STALE.into());
    }
    let current = chapter::Entity::find_by_id(id)
        .filter(chapter::Column::ProjectId.eq(&task.project_id))
        .lock_exclusive()
        .one(txn)
        .await
        .map_err(|error| error.to_string())?
        .ok_or(CHANGED)?;
    verify(commit, &current).map(|_| ())
}

pub(crate) fn restore(
    snapshot: Option<&batch_generation_snapshot::Model>,
    chapter: &chapter::Model,
) -> Result<Option<GeneratedChapterResult>, String> {
    let Some(commit) = pending_commit(snapshot) else {
        return Ok(None);
    };
    let applied = verify(commit, chapter)?;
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
