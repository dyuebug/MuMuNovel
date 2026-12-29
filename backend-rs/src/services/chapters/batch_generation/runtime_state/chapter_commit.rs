//! 批量正文提交与分析之间的恢复点。只记录标识和摘要，正文仍以章节表为准。
use chrono::NaiveDateTime;
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect,
    TransactionTrait,
};
use serde_json::{json, Value};

use super::{load_chapter_generation_snapshot, upsert_batch_generation_runtime_snapshot};
use crate::models::{
    analysis_task, batch_generation_snapshot, batch_generation_task, chapter, generation_history,
    plot_analysis,
};
use crate::services::chapters::analysis::analyze::{AnalysisTaskIdentity, AnalysisTaskStage};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::generation::history_persistence::validated_generation_payload;
use crate::services::chapters::generation::lock_owned_project;
use crate::services::chapters::generation::runtime::GeneratedChapterResult;
use crate::services::chapters::task_status::ChapterTaskStatus;

pub(crate) const STALE: &str = "batch_chapter_attempt_superseded";
pub(crate) const KEY: &str = "batch_chapter_commit_v1";
pub(crate) const LAST_COMPLETED: &str = "batch_last_completed_chapter_id";

fn analysis_retry_count(value: &Value) -> Option<i32> {
    let count = i32::try_from(value.as_i64()?).ok()?;
    (0..super::follow_up_analysis_owner::MAX_ANALYSIS_ATTEMPTS)
        .contains(&count)
        .then_some(count)
}

/// 恢复预检和执行时都只读凭据指定的结果，数据库故障与缺失记录分开处理。
pub(crate) async fn load_linked_analysis(
    db: &impl ConnectionTrait,
    commit: &Value,
) -> Result<Option<plot_analysis::Model>, sea_orm::DbErr> {
    let Some(id) = commit["analysis"]["id"]
        .as_str()
        .filter(|id| !id.is_empty())
    else {
        return Ok(None);
    };
    plot_analysis::Entity::find_by_id(id)
        .lock_shared()
        .one(db)
        .await
}

pub(crate) fn verify_analysis(commit: &Value, row: &plot_analysis::Model) -> Option<(i32, bool)> {
    let link = &commit["analysis"];
    if link["id"] != row.id
        || link["project_id"] != row.project_id
        || commit["chapter_id"] != row.chapter_id
        || row.source_content_digest.as_deref()? != commit["digest"].as_str()?
    {
        return None;
    }
    Some((
        analysis_retry_count(&link["retry_count"])?,
        link["published"].as_bool()?,
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AnalysisAttemptKey {
    pub(super) task_id: Option<String>,
    pub(super) retry_count: i32,
}

impl AnalysisAttemptKey {
    // 即时回调必须来自本章本轮启动。直接分析也必须有显式的 null 子任务 ID。
    fn started(
        snapshot: Option<&batch_generation_snapshot::Model>,
        chapter_id: &str,
    ) -> Option<Self> {
        let state = snapshot?.workflow_runtime_state.as_ref()?;
        if state["last_event"] != "analysis_started"
            || state["analysis_started_chapter_id"] != chapter_id
        {
            return None;
        }
        let task_id = match state.get("analysis_task_id")? {
            Value::Null => None,
            Value::String(id) => Some(id.clone()),
            _ => return None,
        };
        Some(Self {
            task_id,
            retry_count: analysis_retry_count(&state["analysis_retry_count"])?,
        })
    }

    // 结果关联后仅允许发布该结果，不能再落库、重试或写失败。
    fn open(snapshot: Option<&batch_generation_snapshot::Model>, chapter_id: &str) -> Option<Self> {
        if pending_commit(snapshot).is_some_and(|commit| commit.get("analysis").is_some()) {
            return None;
        }
        Self::started(snapshot, chapter_id)
    }

    pub(in crate::services::chapters) fn is_open_child(
        snapshot: &batch_generation_snapshot::Model,
        child: &analysis_task::Model,
    ) -> bool {
        Self::open(Some(snapshot), &child.chapter_id)
            .and_then(|key| key.task_id)
            .as_ref()
            == Some(&child.id)
    }

    fn verify_open(
        &self,
        snapshot: Option<&batch_generation_snapshot::Model>,
        chapter_id: &str,
    ) -> Result<(), String> {
        if Self::open(snapshot, chapter_id).as_ref() != Some(self) {
            return Err(STALE.into());
        }
        Ok(())
    }
}

pub(crate) struct ChapterAttempt<'a> {
    pub task_id: &'a str,
    pub user_id: &'a str,
    pub chapter_id: &'a str,
    pub started_at: Option<NaiveDateTime>,
    pub completed: i32,
    pub retry: i32,
    pub(crate) analysis: Option<&'a AnalysisAttemptKey>,
}

impl<'a> ChapterAttempt<'a> {
    // 准备阶段可能尚未切换到目标章，重试提交时才把它写入任务行。
    pub(crate) fn from_task(task: &'a batch_generation_task::Model, chapter_id: &'a str) -> Self {
        Self {
            task_id: &task.id,
            user_id: &task.user_id,
            chapter_id,
            started_at: task.started_at,
            completed: task.completed_chapters,
            retry: task.current_retry_count,
            analysis: None,
        }
    }

    pub(super) fn for_analysis<'b>(&self, key: &'b AnalysisAttemptKey) -> ChapterAttempt<'b>
    where
        'a: 'b,
    {
        ChapterAttempt {
            analysis: Some(key),
            ..*self
        }
    }

    pub(super) async fn begin_progress(
        &self,
        db: &impl TransactionTrait,
    ) -> Result<DatabaseTransaction, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        self.lock_current_task(&txn).await?;
        Ok(txn)
    }

    pub(crate) fn current_task_query(&self) -> sea_orm::Select<batch_generation_task::Entity> {
        use batch_generation_task::Column;
        batch_generation_task::Entity::find_by_id(self.task_id)
            .filter(Column::Status.eq(ChapterTaskStatus::RUNNING))
            .filter(Column::UserId.eq(self.user_id))
            .filter(Column::CurrentChapterId.eq(self.chapter_id))
            .filter(Column::CompletedChapters.eq(self.completed))
            .filter(Column::CurrentRetryCount.eq(self.retry))
    }

    /// 正文和进度写入都要持有当前尝试的任务行锁，避免迟到事件覆盖后续重试。
    async fn lock_current_task(&self, txn: &impl ConnectionTrait) -> Result<String, String> {
        use batch_generation_task::Column;
        let (project_id, started_at) = self
            .current_task_query()
            .select_only()
            .columns([Column::ProjectId, Column::StartedAt])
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

    // 领取、失败回写和结果提交都必须属于锁内仍有效的同一次分析。
    async fn lock_open_analysis(
        &self,
        txn: &DatabaseTransaction,
        task: AnalysisTaskIdentity<'_>,
    ) -> Result<(Option<batch_generation_snapshot::Model>, i32), String> {
        let project_id = self.lock_current_task(txn).await?;
        let key = self.analysis.ok_or(STALE)?;
        if self.user_id != task.user_id
            || self.chapter_id != task.chapter_id
            || project_id != task.project_id
            || key.task_id.as_deref().unwrap_or_default() != task.task_id
        {
            return Err(STALE.into());
        }
        let snapshot = load_chapter_generation_snapshot(txn, self.task_id).await?;
        key.verify_open(snapshot.as_ref(), self.chapter_id)?;
        Ok((snapshot, key.retry_count))
    }

    pub(in crate::services::chapters) async fn begin_child_transition(
        &self,
        db: &impl TransactionTrait,
        task: AnalysisTaskIdentity<'_>,
        expected_status: &str,
    ) -> Result<DatabaseTransaction, String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        self.lock_open_analysis(&txn, task).await?;
        let status = analysis_task::Entity::find()
            .filter(task.condition())
            .select_only()
            .column(analysis_task::Column::Status)
            .lock_exclusive()
            .into_tuple::<String>()
            .one(&txn)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(AnalysisTaskStage::STATE_CHANGED_ERROR)?;
        // 已独立超时的任务仍走原错误路由。重复派发不能替运行中的执行者消耗重试。
        if status == "failed" {
            return Err(AnalysisTaskStage::STATE_CHANGED_ERROR.into());
        }
        if status != expected_status {
            return Err(STALE.into());
        }
        Ok(txn)
    }

    /// 和正文写入保持相同锁序。模型返回后，旧批次不能再替新一轮写入分析和衍生数据。
    pub(crate) async fn analysis_commit(
        &self,
        txn: &DatabaseTransaction,
        user_id: &str,
        chapter: &chapter::Model,
        analysis_task_id: &str,
    ) -> Result<Option<Value>, String> {
        let task = AnalysisTaskIdentity {
            task_id: analysis_task_id,
            user_id,
            project_id: &chapter.project_id,
            chapter_id: &chapter.id,
        };
        let (snapshot, retry) = self.lock_open_analysis(txn, task).await?;
        let Some(commit) = pending_commit(snapshot.as_ref()) else {
            return Ok(None);
        };
        verify(commit, chapter)?;
        let mut commit = commit.clone();
        commit["analysis"] =
            json!({"project_id":chapter.project_id,"retry_count":retry,"published":false});
        Ok(Some(commit))
    }

    // 调用方持有任务行锁。先排除迟到回调，再判断当前正文是否发生冲突。
    pub(super) async fn verify_analysis_failure(
        &self,
        txn: &DatabaseTransaction,
        project_id: &str,
        expected: &AnalysisAttemptKey,
    ) -> Result<(), String> {
        let snapshot = load_chapter_generation_snapshot(txn, self.task_id).await?;
        expected.verify_open(snapshot.as_ref(), self.chapter_id)?;
        if let Some(commit) = pending_commit(snapshot.as_ref()) {
            self.verify_locked_chapter(txn, project_id, commit).await?;
        }
        Ok(())
    }

    pub(super) async fn persist_analysis_retry(
        &self,
        db: &impl TransactionTrait,
        expected: &AnalysisAttemptKey,
        patch: Value,
    ) -> Result<(), String> {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let project_id = self.lock_current_task(&txn).await?;
        self.verify_analysis_failure(&txn, &project_id, expected)
            .await?;
        upsert_batch_generation_runtime_snapshot(&txn, self.task_id, patch).await?;
        txn.commit().await.map_err(|e| e.to_string())
    }

    pub(super) async fn begin_analysis_progress(
        &self,
        db: &impl TransactionTrait,
    ) -> Result<
        (
            DatabaseTransaction,
            Option<batch_generation_snapshot::Model>,
        ),
        String,
    > {
        let txn = db.begin().await.map_err(|e| e.to_string())?;
        let project_id = self.lock_current_task(&txn).await?;
        let snapshot = load_chapter_generation_snapshot(&txn, self.task_id).await?;
        if let Some(key) = self.analysis {
            if AnalysisAttemptKey::started(snapshot.as_ref(), self.chapter_id).as_ref() != Some(key)
            {
                return Err(STALE.into());
            }
        }
        if let Some(commit) = pending_commit(snapshot.as_ref()) {
            self.verify_locked_chapter(&txn, &project_id, commit)
                .await?;
            if commit
                .get("analysis")
                .is_some_and(|link| link["project_id"] != project_id)
            {
                return Err(CHANGED.into());
            }
        }
        Ok((txn, snapshot))
    }

    async fn verify_locked_chapter(
        &self,
        txn: &impl ConnectionTrait,
        project_id: &str,
        commit: &Value,
    ) -> Result<(), String> {
        let current = chapter::Entity::find_by_id(self.chapter_id)
            .filter(chapter::Column::ProjectId.eq(project_id))
            .lock_exclusive()
            .one(txn)
            .await
            .map_err(|error| error.to_string())?
            .ok_or(CHANGED)?;
        if !lock_owned_project(txn, project_id, self.user_id).await? {
            return Err(CHANGED.into());
        }
        verified_history(txn, self.task_id, &current, commit).await?;
        Ok(())
    }

    pub(crate) async fn lock_model_snapshot(
        &self,
        txn: &DatabaseTransaction,
    ) -> Result<Option<batch_generation_snapshot::Model>, String> {
        let project_id = self.lock_current_task(txn).await?;
        let snapshot = load_chapter_generation_snapshot(txn, self.task_id).await?;
        let Some(key) = self.analysis else {
            verify_open_generation(snapshot.as_ref())?;
            return Ok(snapshot);
        };
        key.verify_open(snapshot.as_ref(), self.chapter_id)?;
        // 子任务可以独立超时。沿用分析提交的状态冲突错误，让当前批次按原规则处理重试。
        if let Some(task_id) = key.task_id.as_deref() {
            let identity = AnalysisTaskIdentity {
                task_id,
                user_id: self.user_id,
                project_id: &project_id,
                chapter_id: self.chapter_id,
            };
            analysis_task::Entity::find()
                .filter(identity.condition())
                .filter(analysis_task::Column::Status.eq("running"))
                .select_only()
                .column(analysis_task::Column::Id)
                .lock_shared()
                .into_tuple::<String>()
                .one(txn)
                .await
                .map_err(|e| e.to_string())?
                .ok_or(AnalysisTaskStage::STATE_CHANGED_ERROR)?;
        }
        Ok(snapshot)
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
        verify_open_generation(snapshot.as_ref())
    }

    pub async fn record(
        &self,
        txn: &impl ConnectionTrait,
        project_id: &str,
        history_id: &str,
        result: &GeneratedChapterResult,
    ) -> Result<(), String> {
        if result.chapter_id != self.chapter_id {
            return Err(CHANGED.into());
        }
        // 正文（或候选快照）已锁定，即使字数差为零也要在提交前复核归属。
        if !lock_owned_project(txn, project_id, self.user_id).await? {
            return Err(CHANGED.into());
        }
        if !result.writes_chapter_content() {
            return Ok(());
        }
        upsert_batch_generation_runtime_snapshot(
            txn,
            self.task_id,
            json!({
                (KEY): {
                    "task_id": self.task_id,
                    "history_id": history_id,
                    "chapter_id": result.chapter_id,
                    "digest": chapter_content_digest(&result.content),
                    "applied": result.content_applied,
                    "quality_gate_action": result.quality_gate_action,
                    "quality_metrics": result.quality_metrics,
                }
            }),
        )
        .await?;
        Ok(())
    }
}

fn verify_open_generation(
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), String> {
    if pending_commit(snapshot).is_some() {
        return Err(STALE.into());
    }
    verify_generation_stage(snapshot)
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

// 普通失败只属于生成阶段。加载失败的目标章可能尚未写入任务行，须比较加载前的位置。
pub(super) fn verify_generation_failure(
    task: &batch_generation_task::Model,
    expected_chapter_id: Option<&str>,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), String> {
    if task.current_chapter_id.as_deref() != expected_chapter_id {
        return Err(STALE.into());
    }
    verify_generation_stage(snapshot)
}

// 生成和分析共享生成重试计数。进入分析后，只允许分析流程和明确的收尾操作推进。
pub(super) fn verify_generation_stage(
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), String> {
    if analysis_in_progress(snapshot) || last_event(snapshot) == Some("analysis_completed") {
        return Err(STALE.into());
    }
    Ok(())
}

fn analysis_in_progress(snapshot: Option<&batch_generation_snapshot::Model>) -> bool {
    matches!(
        last_event(snapshot),
        Some("analysis_started" | "analysis_retry")
    )
}

fn last_event(snapshot: Option<&batch_generation_snapshot::Model>) -> Option<&str> {
    snapshot?.workflow_runtime_state.as_ref()?["last_event"].as_str()
}

/// 调用方已锁定任务。只有在同一事务锁定并核对正文后，才能清除待分析凭据。
pub(super) async fn verify_before_clear(
    txn: &impl ConnectionTrait,
    task: &batch_generation_task::Model,
    chapter_id: Option<&str>,
    snapshot: Option<&batch_generation_snapshot::Model>,
) -> Result<(), String> {
    let id = chapter_id.ok_or(STALE)?;
    if task.current_chapter_id.as_deref() != Some(id) {
        return Err(STALE.into());
    }
    // 当前分析持有执行权，迟到的收尾不能清除凭据，也不能把未发布误判为正文冲突。
    if analysis_in_progress(snapshot) {
        return Err(STALE.into());
    }
    let Some(commit) = pending_commit(snapshot) else {
        return Ok(());
    };
    ChapterAttempt::from_task(task, id)
        .verify_locked_chapter(txn, &task.project_id, commit)
        .await?;
    // 关闭分析或分析前的质量重试没有关联。已落库的分析必须先发布才能清除。
    if commit.get("analysis").is_some() {
        let row = load_linked_analysis(txn, commit)
            .await
            .map_err(|e| e.to_string())?
            .ok_or(CHANGED)?;
        if row.project_id != task.project_id
            || !matches!(verify_analysis(commit, &row), Some((_, true)))
        {
            return Err(CHANGED.into());
        }
    }
    Ok(())
}

/// 只有旧凭据可以缺少两个标识。损坏的新凭据不能退回按正文查最近历史。
pub(crate) async fn verified_history(
    db: &impl ConnectionTrait,
    task_id: &str,
    chapter: &chapter::Model,
    commit: &Value,
) -> Result<Option<generation_history::Model>, String> {
    if commit.get("history_id").is_none() && commit.get("task_id").is_none() {
        verify(commit, chapter)?;
        return Ok(None);
    }
    if commit["task_id"] != task_id {
        return Err(CHANGED.into());
    }
    let history_id = commit["history_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or(CHANGED)?;
    let history = generation_history::Entity::find_by_id(history_id)
        .lock_shared()
        .one(db)
        .await
        .map_err(|error| error.to_string())?
        .ok_or(CHANGED)?;
    validated_generation_payload(chapter, &history, commit).ok_or(CHANGED)?;
    Ok(Some(history))
}

pub(crate) async fn restore(
    db: &impl ConnectionTrait,
    task_id: &str,
    snapshot: Option<&batch_generation_snapshot::Model>,
    chapter: &chapter::Model,
) -> Result<Option<GeneratedChapterResult>, String> {
    let Some(commit) = pending_commit(snapshot) else {
        return Ok(None);
    };
    verified_history(db, task_id, chapter, commit).await?;
    let applied = commit["applied"].as_bool().ok_or(CHANGED)?;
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

fn verify(commit: &Value, chapter: &chapter::Model) -> Result<(), String> {
    let content = chapter.content.as_deref().ok_or(CHANGED)?;
    if commit["chapter_id"] != chapter.id || commit["digest"] != chapter_content_digest(content) {
        return Err(CHANGED.into());
    }
    commit["applied"].as_bool().ok_or(CHANGED)?;
    Ok(())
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
