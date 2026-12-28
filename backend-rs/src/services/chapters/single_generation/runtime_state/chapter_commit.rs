//! 单章后台生成提交正文后，恢复只继续原结果的质量判定、分析和终态写入。
use super::SingleGenerationRun;
use crate::models::{batch_generation_snapshot, chapter, generation_history, plot_analysis};
use crate::services::chapters::content_digest::chapter_content_digest;
use crate::services::chapters::generation::runtime::{
    snapshot_persistence_owner::{
        load_chapter_generation_snapshot, upsert_chapter_generation_runtime_snapshot,
    },
    GeneratedChapterResult,
};
use crate::services::chapters::single_generation::result_lifecycle::CHAPTER_GENERATION_HISTORY_MODEL;
use chrono::NaiveDateTime;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait};
use serde_json::{json, Value};

pub(crate) const KEY: &str = "single_chapter_commit_v1";
pub(crate) const CHANGED: &str = "单章正文、历史或提交凭据已变更，请检查后重新发起生成";

pub(crate) fn pending(snapshot: &batch_generation_snapshot::Model) -> Option<&Value> {
    snapshot
        .workflow_runtime_state
        .as_ref()
        .and_then(from_runtime)
}

pub(crate) fn from_runtime(runtime: &Value) -> Option<&Value> {
    runtime.get(KEY).filter(|v| !v.is_null())
}

fn matches_analysis(commit: &Value, project_id: &str, analysis: &plot_analysis::Model) -> bool {
    commit["applied"] == true
        && analysis.project_id == project_id
        && commit["chapter_id"] == analysis.chapter_id
        && analysis
            .source_content_digest
            .as_deref()
            .is_some_and(|digest| commit["digest"] == digest)
}

impl SingleGenerationRun {
    // 调用方已在分析事务中锁住任务和章节。仅候选和旧快照没有正文凭据。
    pub(crate) async fn link_analysis(
        &self,
        txn: &DatabaseTransaction,
        analysis: &plot_analysis::Model,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        let snapshot = load_chapter_generation_snapshot(txn, &self.task_id).await?;
        let Some(mut commit) = snapshot.as_ref().and_then(pending).cloned() else {
            return Ok(());
        };
        if commit["task_id"] != self.task_id
            || commit.get("analysis_id").is_some()
            || !matches_analysis(&commit, &self.project_id, analysis)
        {
            return Err(CHANGED.into());
        }
        commit["analysis_id"] = json!(analysis.id);
        upsert_chapter_generation_runtime_snapshot(txn, &self.task_id, json!({(KEY):commit}), now)
            .await?;
        Ok(())
    }

    /// 锁定任务再查凭据，即使重新加载过章节也不能重复提交同一次生成。
    pub(crate) async fn guard_generation(
        &self,
        txn: &DatabaseTransaction,
        chapter: &chapter::Model,
    ) -> Result<(), String> {
        self.lock_chapter(txn, chapter).await?;
        let snapshot = load_chapter_generation_snapshot(txn, &self.task_id).await?;
        if snapshot.as_ref().and_then(pending).is_some() {
            return Err(Self::STALE.into());
        }
        Ok(())
    }

    pub(crate) async fn record_commit(
        &self,
        txn: &DatabaseTransaction,
        history_id: &str,
        result: &GeneratedChapterResult,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        if result.chapter_id != self.chapter_id {
            return Err(CHANGED.into());
        }
        upsert_chapter_generation_runtime_snapshot(
            txn,
            &self.task_id,
            json!({
                (KEY): {
                    "task_id": self.task_id,
                    "chapter_id": self.chapter_id,
                    "history_id": history_id,
                    "digest": chapter_content_digest(&result.content),
                    "applied": result.content_applied,
                    "quality_gate_action": result.quality_gate_action,
                    "quality_gate_message": result.quality_gate_message,
                }
            }),
            now,
        )
        .await?;
        Ok(())
    }
}

// 预检和领取后共用校验。None 表示凭据无效，不能退回模型重写正文。
pub(crate) async fn restore(
    db: &impl ConnectionTrait,
    task_id: &str,
    project_id: &str,
    chapter_id: &str,
    commit: &Value,
) -> Result<Option<GeneratedChapterResult>, DbErr> {
    let Some(history_id) = commit["history_id"].as_str() else {
        return Ok(None);
    };
    if commit["task_id"] != task_id || commit["chapter_id"] != chapter_id {
        return Ok(None);
    }
    let Some(chapter) = chapter::Entity::find_by_id(chapter_id).one(db).await? else {
        return Ok(None);
    };
    if chapter.project_id != project_id {
        return Ok(None);
    }
    let Some(history) = generation_history::Entity::find_by_id(history_id)
        .one(db)
        .await?
    else {
        return Ok(None);
    };

    if let Some(id) = commit.get("analysis_id") {
        let Some(id) = id.as_str().filter(|id| !id.is_empty()) else {
            return Ok(None);
        };
        let Some(analysis) = plot_analysis::Entity::find_by_id(id).one(db).await? else {
            return Ok(None);
        };
        if !matches_analysis(commit, project_id, &analysis) {
            return Ok(None);
        }
    }
    Ok(result_from_history(chapter, history, commit))
}

fn result_from_history(
    chapter: chapter::Model,
    history: generation_history::Model,
    commit: &Value,
) -> Option<GeneratedChapterResult> {
    // 两行在同一事务使用同一时间写入。比较回读值，兼容两种数据库的时间精度。
    if history.project_id != chapter.project_id
        || history.chapter_id.as_deref() != Some(chapter.id.as_str())
        || history.model.as_deref() != Some(CHAPTER_GENERATION_HISTORY_MODEL)
        || history.created_at.is_none()
        || history.created_at != chapter.updated_at
    {
        return None;
    }

    let content = chapter.content?;
    let payload: Value = serde_json::from_str(history.generated_content.as_deref()?).ok()?;
    let applied = payload["content_applied"].as_bool()?;
    if commit["digest"] != chapter_content_digest(&content)
        || payload["content"] != content
        || commit["applied"] != applied
    {
        return None;
    }
    // 质量门字段可以显式为空，缺失或类型错误时不能默认为通过。
    let quality_field =
        |key: &str| serde_json::from_value::<Option<String>>(commit.get(key)?.clone()).ok();
    Some(GeneratedChapterResult {
        chapter_id: chapter.id,
        chapter_number: chapter.chapter_number,
        title: chapter.title,
        content,
        word_count: chapter.word_count,
        saved_word_count: chapter.word_count,
        chapter_status: chapter.status,
        content_applied: applied,
        provisional_draft_saved: !applied,
        attempt_state: payload["attempt_state"].as_str()?.to_owned(),
        quality_gate_action: quality_field("quality_gate_action")?,
        quality_gate_message: quality_field("quality_gate_message")?,
        quality_metrics: payload
            .get("quality_metrics")
            .filter(|v| !v.is_null())
            .cloned(),
        candidate_gateway_metadata: payload.get("candidate_gateway").cloned(),
        ..Default::default()
    })
}
