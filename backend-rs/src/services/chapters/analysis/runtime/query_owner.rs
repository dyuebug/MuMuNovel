use chrono::{Duration, NaiveDateTime, Utc};
use sea_orm::{
    sea_query::NullOrdering, ColumnTrait, DatabaseConnection, EntityTrait, Order, QueryFilter,
    QueryOrder, QuerySelect, TransactionTrait,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::models::{analysis_task, chapter, plot_analysis, story_memory};
use crate::services::chapters::access::load_accessible_chapter;
use crate::services::chapters::analysis::analyze::{
    apply_analysis_task_state_by_id, load_chapter_analysis_read_context, AnalysisTaskIdentity,
    AnalysisTaskStage, ChapterAnalysisQueryContextError, LoadAnalysisTaskStatusError,
};
use crate::services::chapters::batch_generation::read_context::owned_task_read_state_owner::{
    has_recent_analysis_heartbeat, load_analysis_heartbeats,
};
use crate::services::chapters::crud::ChapterService;
use crate::services::chapters::draft::history::ChapterAnalysisCheckerFragments;
use crate::services::chapters::draft::view_payload::{
    build_chapter_draft_analysis_view_fragments, ChapterDraftAnalysisViewFragments,
};
use crate::services::chapters::quality_metrics_query::{
    build_chapter_analysis_quality_fragments, ChapterAnalysisQualityFragments,
};

const BATCH_ANALYSIS_STATUS_CHAPTER_LIMIT: usize = 200;

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub(crate) struct BatchAnalysisStatusRouteRequest {
    pub(crate) chapter_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct BatchAnalysisStatusRequest {
    chapter_ids: Vec<String>,
}

impl BatchAnalysisStatusRequest {
    fn from_route_request(route_request: BatchAnalysisStatusRouteRequest) -> Self {
        let mut normalized = Vec::new();
        for raw_id in route_request
            .chapter_ids
            .into_iter()
            .take(BATCH_ANALYSIS_STATUS_CHAPTER_LIMIT)
        {
            let chapter_id = raw_id.trim().to_string();
            if !chapter_id.is_empty() && !normalized.contains(&chapter_id) {
                normalized.push(chapter_id);
            }
        }

        Self {
            chapter_ids: normalized,
        }
    }

    fn into_chapter_ids(self) -> Vec<String> {
        self.chapter_ids
    }
}

pub(crate) fn build_batch_analysis_status_request_from_route_payload(
    route_request: BatchAnalysisStatusRouteRequest,
) -> BatchAnalysisStatusRequest {
    BatchAnalysisStatusRequest::from_route_request(route_request)
}

fn format_datetime(value: Option<NaiveDateTime>) -> Option<String> {
    value.map(|datetime| datetime.format("%Y-%m-%dT%H:%M:%S").to_string())
}

fn classify_analysis_error_code(error_message: Option<&str>) -> Option<&'static str> {
    let message = error_message?;
    if message.contains("正在重试(") {
        Some("retrying")
    } else if message.contains("JSON解析失败") || message.contains("AI返回格式异常") {
        Some("json_parse_failed")
    } else if message.contains("AI响应为空或过短") {
        Some("ai_empty")
    } else if message.contains("流式响应中断") || message.contains("流式生成出错") {
        Some("stream_interrupted")
    } else if message.contains("任务超时") || message.contains("启动超时") {
        Some("timeout")
    } else if message.contains("章节不存在或内容为空") {
        Some("chapter_empty")
    } else if message.contains("项目不存在") {
        Some("project_missing")
    } else {
        Some("unknown")
    }
}

fn empty_batch_analysis_task_status_payload() -> Value {
    json!({
        "project_id": "",
        "total": 0,
        "items": {},
    })
}

fn build_batch_analysis_task_status_payload(
    response_project_id: String,
    items: Map<String, Value>,
) -> Value {
    json!({
        "project_id": response_project_id,
        "total": items.len(),
        "items": items,
    })
}

pub(in crate::services::chapters) const RUNNING_ANALYSIS_TIMEOUT_MINUTES: i64 = 10;

fn running_timeout_minutes(task: &analysis_task::Model) -> i64 {
    if task
        .error_message
        .as_deref()
        .is_some_and(|message| message.contains("重试"))
    {
        15
    } else {
        RUNNING_ANALYSIS_TIMEOUT_MINUTES
    }
}

/// 超过自身期限才需要检查批次心跳。缺少领取时间时不能推断超时。
pub(in crate::services::chapters) fn overdue_analysis_cutoff(
    task: &analysis_task::Model,
    now: NaiveDateTime,
) -> Option<NaiveDateTime> {
    let started = task.started_at?;
    let activity = task
        .heartbeat_at
        .filter(|at| *at > started && *at <= now)
        .unwrap_or(started);
    let cutoff = now - Duration::minutes(running_timeout_minutes(task));
    (activity < cutoff).then_some(cutoff)
}

pub(in crate::services::chapters) fn pending_analysis_cutoff(now: NaiveDateTime) -> NaiveDateTime {
    now - Duration::minutes(3)
}

fn resolve_analysis_task_auto_recovery_error(
    task: &analysis_task::Model,
    now: NaiveDateTime,
) -> Option<(AnalysisTaskStage, String)> {
    match task.status.as_str() {
        "running" => {
            overdue_analysis_cutoff(task, now)?;
            let minutes = running_timeout_minutes(task);
            Some((
                AnalysisTaskStage::Failed(task.started_at?),
                format!("任务超时（超过{minutes}分钟未完成，已自动恢复）"),
            ))
        }
        "pending" => {
            let created = task.created_at?;
            (created < pending_analysis_cutoff(now)).then(|| {
                (
                    AnalysisTaskStage::StartTimedOut(created),
                    "任务启动超时（超过3分钟未启动，已自动恢复）".to_string(),
                )
            })
        }
        _ => None,
    }
}

async fn recover_analysis_task_if_needed(
    db: &DatabaseConnection,
    task: analysis_task::Model,
    now: NaiveDateTime,
) -> Result<Option<(analysis_task::Model, bool)>, sea_orm::DbErr> {
    if resolve_analysis_task_auto_recovery_error(&task, now).is_none() {
        return Ok(Some((task, false)));
    }
    // 查询后任务可能已被领取或完成。只对疑似超时的记录加锁并复核最新期限。
    let txn = db.begin().await?;
    let query = analysis_task::Entity::find().filter(AnalysisTaskIdentity::from(&task).condition());
    let result = recover_analysis_in_transaction(&txn, query, now).await?;
    txn.commit().await?;
    Ok(result)
}

/// 前台查询和批次对账等待行锁，后台扫描跳过忙行。
pub(in crate::services::chapters) async fn recover_analysis_in_transaction(
    txn: &sea_orm::DatabaseTransaction,
    query: sea_orm::Select<analysis_task::Entity>,
    now: NaiveDateTime,
) -> Result<Option<(analysis_task::Model, bool)>, sea_orm::DbErr> {
    let Some(current) = query.lock_exclusive().one(txn).await? else {
        return Ok(None);
    };
    recover_locked_analysis(txn, current, now).await.map(Some)
}

/// 调用方必须在当前事务中锁定并重读分析任务。
pub(in crate::services::chapters) async fn recover_locked_analysis(
    txn: &sea_orm::DatabaseTransaction,
    current: analysis_task::Model,
    now: NaiveDateTime,
) -> Result<(analysis_task::Model, bool), sea_orm::DbErr> {
    // 等待行锁期间可能有心跳提交，不能用锁前时间把它当作未来活动。
    let now = now.max(Utc::now().naive_utc());
    let Some((stage, error_message)) = resolve_analysis_task_auto_recovery_error(&current, now)
    else {
        return Ok((current, false));
    };
    if current.status == "running" {
        let cutoff = now - Duration::minutes(running_timeout_minutes(&current));
        let batches = load_analysis_heartbeats(txn, [&current]).await?;
        if has_recent_analysis_heartbeat(&batches, &current, cutoff, Utc::now().naive_utc())? {
            return Ok((current, false));
        }
    }
    let updated =
        apply_analysis_task_state_by_id(txn, (&current).into(), stage, Some(error_message), now)
            .await?;
    Ok(match updated {
        Some(row) => (row, true),
        None => (current, false),
    })
}

async fn latest_analysis_task(
    db: &DatabaseConnection,
    user_id: &str,
    chapter: &chapter::Model,
) -> Result<Option<analysis_task::Model>, sea_orm::DbErr> {
    use analysis_task::Column;
    analysis_task::Entity::find()
        .filter(Column::UserId.eq(user_id))
        .filter(Column::ProjectId.eq(&chapter.project_id))
        .filter(Column::ChapterId.eq(&chapter.id))
        .order_by_with_nulls(Column::CreatedAt, Order::Desc, NullOrdering::Last)
        .order_by_asc(Column::Id)
        .limit(1)
        .one(db)
        .await
}

async fn has_chapter_analysis_result(
    db: &DatabaseConnection,
    task: &analysis_task::Model,
) -> Result<bool, sea_orm::DbErr> {
    let result = plot_analysis::Entity::find()
        .filter(plot_analysis::Column::ProjectId.eq(&task.project_id))
        .filter(plot_analysis::Column::ChapterId.eq(&task.chapter_id))
        .select_only()
        .column(plot_analysis::Column::Id)
        .limit(1)
        .into_tuple::<String>()
        .one(db)
        .await?;

    Ok(result.is_some())
}

fn missing_analysis_result_status_payload(chapter_id: &str) -> Value {
    json!({
        "has_task": false,
        "chapter_id": chapter_id,
        "status": "none",
        "progress": 0,
        "error_message": "分析任务已完成，但分析结果缺失，请重新分析",
        "error_code": "analysis_missing",
        "auto_recovered": false,
        "missing_result": true,
        "task_id": null,
        "created_at": null,
        "started_at": null,
        "completed_at": null,
    })
}

pub async fn analysis_task_status_payload(
    db: &DatabaseConnection,
    chapter_id: &str,
    task: Option<analysis_task::Model>,
) -> Result<Value, sea_orm::DbErr> {
    let current = match task {
        Some(task) => recover_analysis_task_if_needed(db, task, Utc::now().naive_utc()).await?,
        None => None,
    };
    let Some((task, auto_recovered)) = current else {
        return Ok(json!({
            "has_task": false,
            "chapter_id": chapter_id,
            "status": "none",
            "progress": 0,
            "error_message": null,
            "auto_recovered": false,
            "task_id": null,
            "created_at": null,
            "started_at": null,
            "completed_at": null,
        }));
    };

    if task.status == "completed" && !has_chapter_analysis_result(db, &task).await? {
        return Ok(missing_analysis_result_status_payload(chapter_id));
    }

    Ok(json!({
        "has_task": true,
        "task_id": task.id,
        "chapter_id": task.chapter_id,
        "status": task.status,
        "progress": task.progress,
        "error_message": task.error_message,
        "error_code": classify_analysis_error_code(task.error_message.as_deref()),
        "auto_recovered": auto_recovered,
        "created_at": format_datetime(task.created_at),
        "started_at": format_datetime(task.started_at),
        "completed_at": format_datetime(task.completed_at),
    }))
}

pub async fn load_analysis_task_status_payload(
    db: &DatabaseConnection,
    user_id: &str,
    chapter_id: &str,
) -> Result<Value, LoadAnalysisTaskStatusError> {
    let chapter = load_accessible_chapter(db, chapter_id, user_id)
        .await
        .map_err(LoadAnalysisTaskStatusError::Chapter)?;

    let task = latest_analysis_task(db, user_id, &chapter)
        .await
        .map_err(|error| LoadAnalysisTaskStatusError::Internal(error.to_string()))?;
    analysis_task_status_payload(db, chapter_id, task)
        .await
        .map_err(|error| LoadAnalysisTaskStatusError::Internal(error.to_string()))
}

pub async fn load_batch_analysis_task_status_payload(
    db: &DatabaseConnection,
    user_id: &str,
    request: BatchAnalysisStatusRequest,
) -> Result<Value, String> {
    let chapter_ids = request.into_chapter_ids();
    if chapter_ids.is_empty() {
        return Ok(empty_batch_analysis_task_status_payload());
    }

    let mut response_project_id = String::new();
    let mut items = Map::new();
    for chapter_id in &chapter_ids {
        let chapter = ChapterService::get(db, chapter_id, user_id)
            .await
            .map_err(|error| error.to_string())?;

        if let Some(chapter) = chapter {
            if response_project_id.is_empty() {
                response_project_id = chapter.project_id.clone();
            }
            let task = latest_analysis_task(db, user_id, &chapter)
                .await
                .map_err(|error| error.to_string())?;
            let payload = analysis_task_status_payload(db, chapter_id, task)
                .await
                .map_err(|error| error.to_string())?;
            items.insert(chapter_id.clone(), payload);
        } else {
            let payload = analysis_task_status_payload(db, chapter_id, None)
                .await
                .map_err(|error| error.to_string())?;
            items.insert(chapter_id.clone(), payload);
        }
    }

    Ok(build_batch_analysis_task_status_payload(
        response_project_id,
        items,
    ))
}

pub enum LoadChapterAnalysisViewPayloadError {
    Context(ChapterAnalysisQueryContextError),
    AnalysisNotFound,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChapterAnalysisViewOptions {
    include_full_draft: bool,
}

impl ChapterAnalysisViewOptions {
    pub fn new(include_full_draft: bool) -> Self {
        Self { include_full_draft }
    }

    fn include_full_draft(self) -> bool {
        self.include_full_draft
    }
}

fn value_or_null(value: Option<Value>) -> Value {
    value.unwrap_or(Value::Null)
}

fn array_or_empty(value: Option<Value>) -> Value {
    value.filter(Value::is_array).unwrap_or_else(|| json!([]))
}

fn f64_or_zero(value: Option<f64>) -> Value {
    json!(value.unwrap_or(0.0))
}

fn build_chapter_analysis_view_payload(
    chapter: &chapter::Model,
    analysis: plot_analysis::Model,
    memories: Vec<story_memory::Model>,
    checker_fragments: ChapterAnalysisCheckerFragments,
    draft_fragments: ChapterDraftAnalysisViewFragments,
    quality_fragments: ChapterAnalysisQualityFragments,
) -> Value {
    let analysis_created_at = format_datetime(analysis.created_at);
    let created_at = analysis_created_at
        .clone()
        .or_else(|| format_datetime(chapter.updated_at))
        .unwrap_or_default();

    json!({
        "chapter_id": chapter.id,
        "analysis": {
            "id": analysis.id,
            "project_id": analysis.project_id,
            "chapter_id": analysis.chapter_id,
            "plot_stage": analysis.plot_stage,
            "conflict_level": analysis.conflict_level,
            "conflict_types": array_or_empty(analysis.conflict_types),
            "emotional_tone": analysis.emotional_tone,
            "emotional_intensity": f64_or_zero(analysis.emotional_intensity),
            "emotional_curve": value_or_null(analysis.emotional_curve),
            "hooks": array_or_empty(analysis.hooks),
            "hooks_count": analysis.hooks_count,
            "hooks_avg_strength": analysis.hooks_avg_strength,
            "foreshadows": array_or_empty(analysis.foreshadows),
            "foreshadows_planted": analysis.foreshadows_planted,
            "foreshadows_resolved": analysis.foreshadows_resolved,
            "plot_points": array_or_empty(analysis.plot_points),
            "plot_points_count": analysis.plot_points_count,
            "character_states": array_or_empty(analysis.character_states),
            "scenes": array_or_empty(analysis.scenes),
            "pacing": analysis.pacing,
            "overall_quality_score": f64_or_zero(analysis.overall_quality_score),
            "pacing_score": f64_or_zero(analysis.pacing_score),
            "engagement_score": f64_or_zero(analysis.engagement_score),
            "coherence_score": f64_or_zero(analysis.coherence_score),
            "analysis_report": analysis.analysis_report,
            "suggestions": array_or_empty(analysis.suggestions),
            "word_count": analysis.word_count,
            "dialogue_ratio": f64_or_zero(analysis.dialogue_ratio),
            "description_ratio": f64_or_zero(analysis.description_ratio),
            "created_at": analysis_created_at,
        },
        "memories": memories.into_iter().map(|memory| json!({
            "id": memory.id,
            "type": memory.memory_type,
            "title": memory.title,
            "content": memory.content,
            "importance": memory.importance_score,
            "tags": value_or_null(memory.tags),
            "is_foreshadow": memory.is_foreshadow != 0,
            "position": memory.chapter_position,
            "related_characters": value_or_null(memory.related_characters),
        })).collect::<Vec<_>>(),
        "checker_result": checker_fragments.checker_result,
        "checker_created_at": checker_fragments.checker_created_at,
        "auto_revision_draft": draft_fragments.auto_revision_draft,
        "candidate_draft": draft_fragments.candidate_draft,
        "quality_metrics": quality_fragments.quality_metrics,
        "quality_metrics_summary": quality_fragments.quality_metrics_summary,
        "created_at": created_at,
    })
}

pub async fn load_chapter_analysis_view_payload(
    db: &DatabaseConnection,
    chapter: &chapter::Model,
    options: ChapterAnalysisViewOptions,
) -> Result<Value, LoadChapterAnalysisViewPayloadError> {
    let chapter_id = chapter.id.clone();

    let analysis = plot_analysis::Entity::find()
        .filter(plot_analysis::Column::ProjectId.eq(&chapter.project_id))
        .filter(plot_analysis::Column::ChapterId.eq(&chapter_id))
        .order_by_desc(plot_analysis::Column::CreatedAt)
        .one(db)
        .await
        .map_err(|error| {
            LoadChapterAnalysisViewPayloadError::Context(
                ChapterAnalysisQueryContextError::Internal(error.to_string()),
            )
        })?
        .ok_or(LoadChapterAnalysisViewPayloadError::AnalysisNotFound)?;

    let memories = story_memory::Entity::find()
        .filter(story_memory::Column::ProjectId.eq(&chapter.project_id))
        .filter(story_memory::Column::ChapterId.eq(Some(chapter_id.clone())))
        .order_by_desc(story_memory::Column::ImportanceScore)
        .all(db)
        .await
        .map_err(|error| {
            LoadChapterAnalysisViewPayloadError::Context(
                ChapterAnalysisQueryContextError::Internal(error.to_string()),
            )
        })?;
    let read_context = load_chapter_analysis_read_context(db, &chapter_id)
        .await
        .map_err(|error| {
            LoadChapterAnalysisViewPayloadError::Context(
                ChapterAnalysisQueryContextError::Internal(error),
            )
        })?;

    let checker_fragments =
        ChapterAnalysisCheckerFragments::from_histories(&read_context.histories);
    let draft_fragments = build_chapter_draft_analysis_view_fragments(
        &read_context.histories,
        read_context.candidate_attempt.as_ref(),
        chapter.updated_at,
        options.include_full_draft(),
    );
    let quality_fragments = build_chapter_analysis_quality_fragments(
        &read_context.histories,
        read_context.candidate_attempt.as_ref(),
    );

    Ok(build_chapter_analysis_view_payload(
        chapter,
        analysis,
        memories,
        checker_fragments,
        draft_fragments,
        quality_fragments,
    ))
}

pub async fn load_owned_chapter_analysis_view_payload(
    db: &DatabaseConnection,
    chapter_id: &str,
    user_id: &str,
    options: ChapterAnalysisViewOptions,
) -> Result<Value, LoadChapterAnalysisViewPayloadError> {
    let chapter = load_accessible_chapter(db, chapter_id, user_id)
        .await
        .map_err(|error| {
            LoadChapterAnalysisViewPayloadError::Context(ChapterAnalysisQueryContextError::Chapter(
                error,
            ))
        })?;

    load_chapter_analysis_view_payload(db, &chapter, options).await
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, NaiveDate, Utc};
    use serde_json::json;

    use super::{
        build_batch_analysis_status_request_from_route_payload,
        build_batch_analysis_task_status_payload, classify_analysis_error_code,
        empty_batch_analysis_task_status_payload, missing_analysis_result_status_payload,
        resolve_analysis_task_auto_recovery_error, BatchAnalysisStatusRouteRequest,
    };
    use crate::models::analysis_task;
    use crate::services::chapters::batch_generation::read_context::task_recovery_owner::observe_running_analysis_page;

    fn build_task(status: &str) -> analysis_task::Model {
        analysis_task::Model {
            id: "task-1".to_string(),
            chapter_id: "chapter-1".to_string(),
            user_id: "user-1".to_string(),
            project_id: "project-1".to_string(),
            status: status.to_string(),
            progress: 35,
            error_message: None,
            created_at: None,
            started_at: None,
            heartbeat_at: None,
            completed_at: None,
        }
    }

    async fn create_analysis_table(db: &sea_orm::DatabaseConnection) {
        use sea_orm::{ConnectionTrait, Schema};
        let backend = db.get_database_backend();
        db.execute(
            backend.build(&Schema::new(backend).create_table_from_entity(analysis_task::Entity)),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn monitor_expires_only_unclaimed_analysis_without_client_reads() {
        use crate::services::chapters::batch_generation::read_context::task_recovery_owner::monitor_chapter_tasks;
        use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel};
        use tokio::time::{sleep, timeout, Duration as Wait};

        let db = crate::services::chapters::test_support::task_db().await;
        create_analysis_table(&db).await;
        let now = Utc::now().naive_utc();
        let old = Some(now - Duration::minutes(20));
        let mut preserved = Vec::new();
        for (id, status, created) in [
            ("lost", "pending", old),
            ("fresh", "pending", Some(now)),
            ("undated", "pending", None),
            ("claimed", "running", old),
            ("done", "completed", old),
        ] {
            let mut row = build_task(status);
            row.id = id.into();
            row.created_at = created;
            if status == "running" {
                row.started_at = old;
            }
            let saved = row.into_active_model().insert(&db).await.unwrap();
            if id != "lost" {
                preserved.push(saved);
            }
        }
        let worker = tokio::spawn(monitor_chapter_tasks(db.clone()));
        // 直接读表，避免状态接口自身的超时复核掩盖漏扫。
        let expired = timeout(Wait::from_secs(3), async {
            loop {
                let row = analysis_task::Entity::find_by_id("lost")
                    .one(&db)
                    .await
                    .unwrap()
                    .unwrap();
                if row.status == "failed" {
                    break row;
                }
                sleep(Wait::from_millis(10)).await;
            }
        })
        .await;
        worker.abort();
        let expired = expired.expect("startup did not reconcile lost analysis");
        assert_eq!(expired.progress, 0);
        assert_eq!(
            classify_analysis_error_code(expired.error_message.as_deref()),
            Some("timeout")
        );
        assert!(expired.started_at.is_none() && expired.completed_at.is_some());
        for row in preserved {
            assert_eq!(
                analysis_task::Entity::find_by_id(&row.id)
                    .one(&db)
                    .await
                    .unwrap(),
                Some(row)
            );
        }
    }

    #[test]
    fn should_classify_known_analysis_error_codes() {
        let cases = [
            (Some("正在重试(1/3)：临时失败"), Some("retrying")),
            (Some("JSON解析失败：字段缺失"), Some("json_parse_failed")),
            (Some("AI返回格式异常：不是对象"), Some("json_parse_failed")),
            (Some("AI响应为空或过短"), Some("ai_empty")),
            (Some("流式响应中断：连接关闭"), Some("stream_interrupted")),
            (
                Some("流式生成出错：provider failed"),
                Some("stream_interrupted"),
            ),
            (Some("任务超时（超过10分钟未完成）"), Some("timeout")),
            (Some("启动超时（超过3分钟未启动）"), Some("timeout")),
            (Some("章节不存在或内容为空"), Some("chapter_empty")),
            (Some("项目不存在"), Some("project_missing")),
        ];

        for (message, expected) in cases {
            assert_eq!(classify_analysis_error_code(message), expected);
        }
    }

    #[tokio::test]
    async fn running_analysis_scan_respects_activity_and_retry_windows_without_writing() {
        use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, QueryOrder};
        let db = crate::services::chapters::test_support::task_db().await;
        create_analysis_table(&db).await;
        let now = Utc::now().naive_utc();
        for (id, age, heartbeat_age, retry) in [
            ("expired", Some(12), None, false),
            ("future-heartbeat", Some(12), Some(-1), false),
            ("independent", Some(30), Some(2), false),
            ("old-retry", Some(30), Some(16), true),
            ("recent", Some(2), None, false),
            ("retry", Some(30), Some(12), true),
            ("undated", None, Some(1), false),
        ] {
            let mut task = build_task("running");
            task.id = id.into();
            task.started_at = age.map(|minutes| now - Duration::minutes(minutes));
            task.heartbeat_at = heartbeat_age.map(|minutes| now - Duration::minutes(minutes));
            task.error_message = retry.then(|| "正在重试(1/3)".into());
            task.into_active_model().insert(&db).await.unwrap();
        }
        let rows = || {
            analysis_task::Entity::find()
                .order_by_asc(analysis_task::Column::Id)
                .all(&db)
        };
        let before = rows().await.unwrap();
        let page = observe_running_analysis_page(&db, None).await.unwrap();
        assert_eq!((page.inactive, page.undated, page.unreadable), (3, 1, 0));
        assert_eq!(page.sample_inactive_task_id.as_deref(), Some("expired"));
        assert!(page.next.is_none());
        assert_eq!(rows().await.unwrap(), before);
    }

    #[tokio::test]
    async fn running_analysis_scan_skips_fresh_rows_and_advances_past_bad_page_tail() {
        use sea_orm::{ActiveModelTrait, ConnectionTrait, IntoActiveModel};
        let db = crate::services::chapters::test_support::task_db().await;
        create_analysis_table(&db).await;
        let now = Utc::now().naive_utc();
        let mut task = build_task("running");
        task.started_at = Some(now - Duration::minutes(20));
        for n in 0..66 {
            task.id = format!("a-{n:02}");
            task.heartbeat_at = (n == 0).then_some(now);
            task.clone().into_active_model().insert(&db).await.unwrap();
        }
        db.execute_unprepared("UPDATE analysis_tasks SET progress = 'bad' WHERE id = 'a-64'")
            .await
            .unwrap();
        let first = observe_running_analysis_page(&db, None).await.unwrap();
        assert_eq!((first.inactive, first.unreadable), (63, 1));
        assert_eq!(first.next.as_deref(), Some("a-64"));
        let last = observe_running_analysis_page(&db, first.next.as_deref())
            .await
            .unwrap();
        assert_eq!(last.sample_inactive_task_id.as_deref(), Some("a-65"));
        assert!(last.next.is_none());
    }

    #[tokio::test]
    async fn pending_analysis_scan_isolates_failed_writes_and_corrupt_page_tail() {
        use crate::services::chapters::batch_generation::read_context::task_recovery_owner::expire_pending_analysis_page;
        use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, IntoActiveModel};

        let db = crate::services::chapters::test_support::task_db().await;
        create_analysis_table(&db).await;
        let mut task = build_task("pending");
        task.created_at = Some(Utc::now().naive_utc() - Duration::minutes(4));
        for n in 0..65 {
            task.id = format!("a-{n:02}");
            task.clone().into_active_model().insert(&db).await.unwrap();
        }
        db.execute_unprepared("UPDATE analysis_tasks SET progress = 'bad' WHERE id = 'a-63'")
            .await
            .unwrap();
        db.execute_unprepared(
            "CREATE TRIGGER reject_first AFTER UPDATE ON analysis_tasks
             WHEN NEW.id = 'a-00' BEGIN SELECT RAISE(ABORT, 'fixture'); END",
        )
        .await
        .unwrap();
        let first = expire_pending_analysis_page(&db, None).await.unwrap();
        assert_eq!((first.expired, first.failed, first.unreadable), (62, 1, 1));
        assert_eq!(first.next.as_deref(), Some("a-63"));
        let last = expire_pending_analysis_page(&db, first.next.as_deref())
            .await
            .unwrap();
        assert_eq!(last.expired, 1);
        assert!(last.next.is_none());
        let retained = analysis_task::Entity::find_by_id("a-00")
            .one(&db)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(retained.status, "pending");
        assert!(retained.completed_at.is_none());
        db.execute_unprepared("DROP TRIGGER reject_first")
            .await
            .unwrap();
        let retry = expire_pending_analysis_page(&db, None).await.unwrap();
        assert_eq!((retry.expired, retry.unreadable), (1, 1));
    }

    #[tokio::test]
    #[ignore = "requires a fresh isolated PostgreSQL database"]
    async fn postgres_pending_analysis_scan_respects_claim_and_revisits_busy_rows() {
        use crate::services::chapters::batch_generation::read_context::task_recovery_owner::expire_pending_analysis_page;
        use sea_orm::{
            ActiveModelTrait, Database, EntityTrait, IntoActiveModel, QuerySelect, TransactionTrait,
        };
        use tokio::time::{timeout, Duration as Wait};
        let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
            .await
            .unwrap();
        create_analysis_table(&db).await;
        let mut task = build_task("pending");
        task.created_at = Some(Utc::now().naive_utc() - Duration::minutes(20));
        for id in ["busy", "claimed", "lost"] {
            task.id = id.into();
            task.clone().into_active_model().insert(&db).await.unwrap();
        }
        let txn = db.begin().await.unwrap();
        analysis_task::Entity::find_by_id("busy")
            .lock_exclusive()
            .one(&txn)
            .await
            .unwrap()
            .unwrap();
        task.id = "claimed".into();
        let claimed = super::apply_analysis_task_state_by_id(
            &txn,
            (&task).into(),
            super::AnalysisTaskStage::Running,
            None,
            Utc::now().naive_utc(),
        )
        .await
        .unwrap()
        .unwrap();
        let page = timeout(Wait::from_secs(3), expire_pending_analysis_page(&db, None))
            .await
            .expect("scanner blocked behind claim")
            .unwrap();
        assert_eq!((page.expired, page.deferred, page.failed), (1, 2, 0));
        txn.commit().await.unwrap();
        assert_eq!(
            expire_pending_analysis_page(&db, None)
                .await
                .unwrap()
                .expired,
            1
        );
        assert_eq!(
            analysis_task::Entity::find_by_id("claimed")
                .one(&db)
                .await
                .unwrap(),
            Some(claimed)
        );
        task.id = "lost".into();
        assert!(super::apply_analysis_task_state_by_id(
            &db,
            (&task).into(),
            super::AnalysisTaskStage::Running,
            None,
            Utc::now().naive_utc()
        )
        .await
        .unwrap()
        .is_none());
        assert_eq!(
            expire_pending_analysis_page(&db, None)
                .await
                .unwrap()
                .expired,
            0
        );
    }

    #[test]
    fn should_classify_unknown_and_missing_analysis_error_codes() {
        assert_eq!(
            classify_analysis_error_code(Some("供应商返回未知错误")),
            Some("unknown")
        );
        assert_eq!(classify_analysis_error_code(None), None);
    }

    #[tokio::test]
    async fn analysis_timeout_accepts_legacy_sqlite_microsecond_timestamps() {
        use sea_orm::{ActiveModelTrait, ConnectionTrait, EntityTrait, IntoActiveModel};
        let db = crate::services::chapters::test_support::task_db().await;
        create_analysis_table(&db).await;
        for status in ["pending", "running"] {
            let mut task = build_task(status);
            task.id = status.into();
            task.into_active_model().insert(&db).await.unwrap();
        }
        db.execute_unprepared(
            "UPDATE analysis_tasks SET created_at = '2020-01-01 00:00:00.000000',
             started_at = CASE WHEN status = 'running' THEN '2020-01-01 00:00:01.123000' END",
        )
        .await
        .unwrap();
        let rows = analysis_task::Entity::find().all(&db).await.unwrap();
        assert_eq!(rows.len(), 2);
        for row in rows {
            if let Some(started) = row.started_at {
                let late = super::apply_analysis_task_state_by_id(
                    &db,
                    (&row).into(),
                    super::AnalysisTaskStage::Failed(started + Duration::nanoseconds(1)),
                    Some("wrong claim".into()),
                    Utc::now().naive_utc(),
                )
                .await
                .unwrap();
                assert!(late.is_none());
            }
            let (result, changed) =
                super::recover_analysis_task_if_needed(&db, row, Utc::now().naive_utc())
                    .await
                    .unwrap()
                    .unwrap();
            assert!(
                changed,
                "legacy timestamp prevented timeout for {}",
                result.id
            );
            assert_eq!(result.status, "failed");
        }
    }

    #[tokio::test]
    async fn analysis_timeout_rechecks_current_status_and_deadline() {
        use sea_orm::{ActiveModelTrait, Database, EntityTrait, IntoActiveModel};
        let db = Database::connect("sqlite::memory:").await.unwrap();
        create_analysis_table(&db).await;
        let now = Utc::now().naive_utc();
        let mut stale = build_task("pending");
        stale.created_at = Some(now - Duration::minutes(4));
        let missing =
            super::analysis_task_status_payload(&db, &stale.chapter_id, Some(stale.clone()))
                .await
                .unwrap();
        assert_eq!(missing["status"], "none");
        assert_eq!(missing["auto_recovered"], false);
        for status in ["running", "completed", "failed", "pending"] {
            stale.id = format!("timeout-{status}");
            let mut current = stale.clone();
            current.status = status.into();
            if status == "running" {
                current.started_at = Some(now);
            }
            let saved = current.into_active_model().insert(&db).await.unwrap();
            let (row, changed) = super::recover_analysis_task_if_needed(&db, stale.clone(), now)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(changed, status == "pending", "{status}");
            if changed {
                assert_eq!(row.status, "failed");
                assert!(row.completed_at.is_some());
                let repeated = super::recover_analysis_task_if_needed(&db, stale.clone(), now)
                    .await
                    .unwrap();
                assert_eq!(repeated, Some((row.clone(), false)));
            } else {
                assert_eq!(row, saved);
            }
            assert_eq!(
                analysis_task::Entity::find_by_id(&stale.id)
                    .one(&db)
                    .await
                    .unwrap(),
                Some(row)
            );
        }
        // 同一状态下也必须使用数据库里的启动时间重新计算超时。
        stale.id = "timeout-running".into();
        stale.status = "running".into();
        stale.started_at = Some(now - Duration::minutes(11));
        let (row, changed) = super::recover_analysis_task_if_needed(&db, stale.clone(), now)
            .await
            .unwrap()
            .unwrap();
        assert!(!changed);
        assert_eq!(row.status, "running");
        assert_ne!(row.started_at, stale.started_at);
    }

    #[test]
    fn independent_analysis_heartbeat_only_extends_the_current_running_window() {
        let now = Utc::now().naive_utc();
        for minutes in [10, 15] {
            let mut task = build_task("running");
            task.error_message = (minutes == 15).then(|| "重试".into());
            task.started_at = Some(now - Duration::minutes(20));
            let cutoff = now - Duration::minutes(minutes);
            for (activity, expired) in [
                (None, true),
                (task.started_at, true),
                (Some(cutoff - Duration::microseconds(1)), true),
                (Some(cutoff), false),
                (Some(now), false),
                (Some(now + Duration::microseconds(1)), true),
            ] {
                task.heartbeat_at = activity;
                assert_eq!(
                    resolve_analysis_task_auto_recovery_error(&task, now).is_some(),
                    expired,
                    "window={minutes}, heartbeat={activity:?}"
                );
            }
        }
        let mut pending = build_task("pending");
        pending.created_at = Some(now - Duration::minutes(4));
        pending.heartbeat_at = Some(now);
        assert!(resolve_analysis_task_auto_recovery_error(&pending, now).is_some());
    }

    #[tokio::test]
    #[ignore = "requires a fresh isolated PostgreSQL database"]
    async fn postgres_independent_analysis_heartbeat_serializes_timeout() {
        use super::super::trigger_runtime_owner::refresh_analysis_heartbeat;
        use sea_orm::{
            ActiveModelTrait, Database, EntityTrait, IntoActiveModel, QuerySelect, TransactionTrait,
        };
        use tokio::time::{timeout, Duration as Wait};

        let db = Database::connect(std::env::var("MUMU_R3_POSTGRES_URL").unwrap())
            .await
            .unwrap();
        crate::services::chapters::test_support::create_task_tables(&db).await;
        create_analysis_table(&db).await;
        let mut task = build_task("running");
        task.started_at = Some(Utc::now().naive_utc() - Duration::minutes(12));
        let stale = task.into_active_model().insert(&db).await.unwrap();
        let txn = db.begin().await.unwrap();
        let locked = analysis_task::Entity::find_by_id(&stale.id)
            .lock_exclusive()
            .one(&txn)
            .await
            .unwrap()
            .unwrap();
        let read = super::analysis_task_status_payload(&db, &stale.chapter_id, Some(stale.clone()));
        tokio::pin!(read);
        assert!(timeout(Wait::from_millis(250), &mut read).await.is_err());
        // 心跳提交时间晚于查询开始时间。等待行锁的查询必须按锁内时间重新判定。
        assert!(
            refresh_analysis_heartbeat(&txn, &locked, Utc::now().naive_utc())
                .await
                .unwrap()
        );
        let saved = analysis_task::Entity::find_by_id(&stale.id)
            .one(&txn)
            .await
            .unwrap()
            .unwrap();
        let scan = timeout(Wait::from_secs(3), observe_running_analysis_page(&db, None))
            .await
            .expect("diagnostic waited for the writer")
            .unwrap();
        assert_eq!(scan.inactive, 1);
        txn.commit().await.unwrap();
        assert_eq!(
            observe_running_analysis_page(&db, None)
                .await
                .unwrap()
                .inactive,
            0
        );
        let payload = timeout(Wait::from_secs(5), read).await.unwrap().unwrap();
        assert_eq!(payload["status"], "running");
        assert_eq!(payload["auto_recovered"], false);
        assert!(payload.get("heartbeat_at").is_none());
        assert_eq!(
            analysis_task::Entity::find_by_id(&stale.id)
                .one(&db)
                .await
                .unwrap(),
            Some(saved)
        );

        // 反向顺序。超时事务先提交时，等锁的心跳不得恢复任务或修改终态。
        let mut expired = build_task("running");
        expired.id = "timeout-first".into();
        expired.started_at = stale.started_at;
        let expired = expired.into_active_model().insert(&db).await.unwrap();
        let txn = db.begin().await.unwrap();
        let (failed, changed) = super::recover_analysis_in_transaction(
            &txn,
            analysis_task::Entity::find_by_id(&expired.id),
            Utc::now().naive_utc(),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(changed);
        assert_eq!(failed.status, "failed");
        let late = refresh_analysis_heartbeat(&db, &expired, Utc::now().naive_utc());
        tokio::pin!(late);
        assert!(timeout(Wait::from_millis(250), &mut late).await.is_err());
        txn.commit().await.unwrap();
        assert!(!timeout(Wait::from_secs(5), late).await.unwrap().unwrap());
        assert_eq!(
            analysis_task::Entity::find_by_id(&expired.id)
                .one(&db)
                .await
                .unwrap(),
            Some(failed)
        );
    }

    #[test]
    fn should_resolve_analysis_task_auto_recovery_error_for_running_timeout() {
        let now = NaiveDate::from_ymd_opt(2026, 5, 21)
            .expect("valid date")
            .and_hms_opt(1, 25, 0)
            .expect("valid time");
        let mut task = build_task("running");
        task.started_at = Some(now - Duration::minutes(11));

        let (stage, message) = resolve_analysis_task_auto_recovery_error(&task, now).unwrap();
        assert_eq!(
            stage,
            super::AnalysisTaskStage::Failed(task.started_at.unwrap())
        );
        assert_eq!(message, "任务超时（超过10分钟未完成，已自动恢复）");
    }

    #[test]
    fn should_resolve_analysis_task_auto_recovery_error_for_pending_timeout() {
        let now = NaiveDate::from_ymd_opt(2026, 5, 21)
            .expect("valid date")
            .and_hms_opt(1, 28, 0)
            .expect("valid time");
        let mut task = build_task("pending");
        let cutoff = now - Duration::minutes(3);
        task.created_at = Some(cutoff);
        assert!(resolve_analysis_task_auto_recovery_error(&task, now).is_none());
        let created = cutoff - Duration::microseconds(1);
        task.created_at = Some(created);
        let (stage, message) = resolve_analysis_task_auto_recovery_error(&task, now).unwrap();
        assert_eq!(stage, super::AnalysisTaskStage::StartTimedOut(created));
        assert_eq!(message, "任务启动超时（超过3分钟未启动，已自动恢复）");
    }

    #[test]
    fn should_keep_analysis_task_when_auto_recovery_not_needed() {
        let now = Utc::now().naive_utc();
        let mut task = build_task("running");
        task.started_at = Some(now - Duration::minutes(2));

        let error_message = resolve_analysis_task_auto_recovery_error(&task, now);

        assert_eq!(error_message, None);
    }

    #[test]
    fn should_normalize_batch_analysis_status_request_from_route_ids() {
        let request = build_batch_analysis_status_request_from_route_payload(
            BatchAnalysisStatusRouteRequest {
                chapter_ids: vec![
                    " chapter-1 ".to_string(),
                    "".to_string(),
                    "chapter-2".to_string(),
                    "chapter-1".to_string(),
                    "   ".to_string(),
                ],
            },
        );

        assert_eq!(
            request.into_chapter_ids(),
            vec!["chapter-1".to_string(), "chapter-2".to_string()]
        );
    }

    #[test]
    fn should_build_empty_batch_analysis_task_status_payload() {
        assert_eq!(
            empty_batch_analysis_task_status_payload(),
            json!({
                "project_id": "",
                "total": 0,
                "items": {},
            })
        );
    }

    #[test]
    fn should_build_missing_analysis_result_status_payload() {
        assert_eq!(
            missing_analysis_result_status_payload("chapter-1"),
            json!({
                "has_task": false,
                "chapter_id": "chapter-1",
                "status": "none",
                "progress": 0,
                "error_message": "分析任务已完成，但分析结果缺失，请重新分析",
                "error_code": "analysis_missing",
                "auto_recovered": false,
                "missing_result": true,
                "task_id": null,
                "created_at": null,
                "started_at": null,
                "completed_at": null,
            })
        );
    }

    #[test]
    fn should_build_batch_analysis_task_status_payload() {
        let payload = build_batch_analysis_task_status_payload(
            "project-1".to_string(),
            [(
                "chapter-1".to_string(),
                json!({
                    "has_task": true,
                    "chapter_id": "chapter-1",
                    "status": "running",
                }),
            )]
            .into_iter()
            .collect(),
        );

        assert_eq!(payload["project_id"], "project-1");
        assert_eq!(payload["total"], 1);
        assert_eq!(payload["items"]["chapter-1"]["status"], "running");
    }
}

#[cfg(test)]
mod view_payload_tests {
    use chrono::NaiveDateTime;
    use serde_json::{json, Value};

    use crate::models::{chapter, plot_analysis, story_memory};
    use crate::services::chapters::draft::history::ChapterAnalysisCheckerFragments;
    use crate::services::chapters::draft::view_payload::ChapterDraftAnalysisViewFragments;
    use crate::services::chapters::quality_metrics_query::ChapterAnalysisQualityFragments;

    use super::{
        array_or_empty, build_chapter_analysis_view_payload, f64_or_zero, value_or_null,
        ChapterAnalysisViewOptions,
    };

    fn test_datetime() -> NaiveDateTime {
        NaiveDateTime::parse_from_str("2026-05-17T12:30:45", "%Y-%m-%dT%H:%M:%S")
            .expect("test datetime should parse")
    }

    fn chapter_model() -> chapter::Model {
        chapter::Model {
            id: "chapter-1".to_string(),
            project_id: "project-1".to_string(),
            chapter_number: 1,
            title: "测试章节".to_string(),
            content: Some("正文".to_string()),
            summary: None,
            word_count: 2,
            status: "draft".to_string(),
            outline_id: None,
            sub_index: 0,
            expansion_plan: None,
            created_at: test_datetime(),
            updated_at: Some(test_datetime()),
        }
    }

    fn plot_analysis_model() -> plot_analysis::Model {
        plot_analysis::Model {
            id: "analysis-1".to_string(),
            project_id: "project-1".to_string(),
            chapter_id: "chapter-1".to_string(),
            source_content_digest: None,
            plot_stage: Some("climax".to_string()),
            conflict_level: Some(4),
            conflict_types: Some(json!(["inner"])),
            emotional_tone: Some("tense".to_string()),
            emotional_intensity: Some(0.8),
            emotional_curve: None,
            hooks: None,
            hooks_count: 1,
            hooks_avg_strength: Some(0.7),
            foreshadows: None,
            foreshadows_planted: 2,
            foreshadows_resolved: 1,
            plot_points: Some(json!(["point"])),
            plot_points_count: 1,
            character_states: None,
            scenes: None,
            pacing: Some("fast".to_string()),
            overall_quality_score: Some(88.0),
            pacing_score: Some(86.0),
            engagement_score: Some(87.0),
            coherence_score: Some(89.0),
            analysis_report: Some("report".to_string()),
            suggestions: Some(json!(["suggestion"])),
            word_count: Some(1200),
            dialogue_ratio: Some(0.3),
            description_ratio: Some(0.7),
            created_at: Some(test_datetime()),
        }
    }

    fn memory_model() -> story_memory::Model {
        story_memory::Model {
            id: "memory-1".to_string(),
            project_id: "project-1".to_string(),
            chapter_id: Some("chapter-1".to_string()),
            memory_type: "plot".to_string(),
            title: Some("伏笔".to_string()),
            content: "记忆内容".to_string(),
            full_context: None,
            related_characters: None,
            related_locations: None,
            tags: Some(json!(["tag"])),
            importance_score: Some(0.9),
            story_timeline: 1,
            chapter_position: 20,
            text_length: 4,
            is_foreshadow: 1,
            foreshadow_resolved_at: None,
            foreshadow_strength: None,
            vector_id: None,
            embedding_model: None,
            created_at: Some(test_datetime()),
            updated_at: Some(test_datetime()),
        }
    }

    #[test]
    fn should_convert_optional_value_to_json_null() {
        assert_eq!(value_or_null(Some(json!({"k": "v"}))), json!({"k": "v"}));
        assert_eq!(value_or_null(None), Value::Null);
    }

    #[test]
    fn should_match_python_default_analysis_collections_and_scores() {
        let chapter = chapter_model();
        let mut analysis = plot_analysis_model();
        analysis.conflict_types = None;
        analysis.emotional_intensity = None;
        analysis.hooks = None;
        analysis.foreshadows = None;
        analysis.plot_points = None;
        analysis.character_states = None;
        analysis.scenes = None;
        analysis.overall_quality_score = None;
        analysis.pacing_score = None;
        analysis.engagement_score = None;
        analysis.coherence_score = None;
        analysis.suggestions = None;
        analysis.dialogue_ratio = None;
        analysis.description_ratio = None;

        let payload = build_chapter_analysis_view_payload(
            &chapter,
            analysis,
            vec![],
            ChapterAnalysisCheckerFragments {
                checker_result: None,
                checker_created_at: None,
            },
            ChapterDraftAnalysisViewFragments {
                auto_revision_draft: None,
                candidate_draft: None,
            },
            ChapterAnalysisQualityFragments {
                quality_metrics: None,
                quality_metrics_summary: None,
            },
        );

        assert_eq!(payload["analysis"]["conflict_types"], json!([]));
        assert_eq!(payload["analysis"]["hooks"], json!([]));
        assert_eq!(payload["analysis"]["foreshadows"], json!([]));
        assert_eq!(payload["analysis"]["plot_points"], json!([]));
        assert_eq!(payload["analysis"]["character_states"], json!([]));
        assert_eq!(payload["analysis"]["scenes"], json!([]));
        assert_eq!(payload["analysis"]["suggestions"], json!([]));
        assert_eq!(payload["analysis"]["emotional_intensity"], json!(0.0));
        assert_eq!(payload["analysis"]["overall_quality_score"], json!(0.0));
        assert_eq!(payload["analysis"]["pacing_score"], json!(0.0));
        assert_eq!(payload["analysis"]["engagement_score"], json!(0.0));
        assert_eq!(payload["analysis"]["coherence_score"], json!(0.0));
        assert_eq!(payload["analysis"]["dialogue_ratio"], json!(0.0));
        assert_eq!(payload["analysis"]["description_ratio"], json!(0.0));
    }

    #[test]
    fn should_normalize_analysis_default_helpers() {
        assert_eq!(array_or_empty(None), json!([]));
        assert_eq!(array_or_empty(Some(json!({"k": "v"}))), json!([]));
        assert_eq!(array_or_empty(Some(json!(["x"]))), json!(["x"]));
        assert_eq!(f64_or_zero(None), json!(0.0));
        assert_eq!(f64_or_zero(Some(8.6)), json!(8.6));
    }

    #[test]
    fn should_build_chapter_analysis_view_payload_with_fragments_and_memories() {
        let chapter = chapter_model();
        let payload = build_chapter_analysis_view_payload(
            &chapter,
            plot_analysis_model(),
            vec![memory_model()],
            ChapterAnalysisCheckerFragments {
                checker_result: Some(json!({"score": 91})),
                checker_created_at: Some("2026-05-17T12:30:45".to_string()),
            },
            ChapterDraftAnalysisViewFragments {
                auto_revision_draft: Some(json!({"history_id": "history-1"})),
                candidate_draft: None,
            },
            ChapterAnalysisQualityFragments {
                quality_metrics: Some(json!({"score": 88})),
                quality_metrics_summary: Some(json!({"summary": "ok"})),
            },
        );

        assert_eq!(payload["chapter_id"], "chapter-1");
        assert_eq!(payload["analysis"]["id"], "analysis-1");
        assert_eq!(payload["analysis"]["conflict_types"], json!(["inner"]));
        assert!(payload["analysis"]["emotional_curve"].is_null());
        assert_eq!(payload["memories"][0]["id"], "memory-1");
        assert_eq!(payload["memories"][0]["is_foreshadow"], true);
        assert!(payload["memories"][0]["related_characters"].is_null());
        assert_eq!(payload["checker_result"], json!({"score": 91}));
        assert_eq!(payload["auto_revision_draft"]["history_id"], "history-1");
        assert!(payload["candidate_draft"].is_null());
        assert_eq!(payload["quality_metrics"], json!({"score": 88}));
        assert_eq!(payload["quality_metrics_summary"], json!({"summary": "ok"}));
        assert_eq!(payload["created_at"], "2026-05-17T12:30:45");
    }

    #[test]
    fn should_fallback_analysis_view_created_at_to_chapter_update_time() {
        let chapter = chapter_model();
        let mut analysis = plot_analysis_model();
        analysis.created_at = None;

        let payload = build_chapter_analysis_view_payload(
            &chapter,
            analysis,
            vec![],
            ChapterAnalysisCheckerFragments {
                checker_result: None,
                checker_created_at: None,
            },
            ChapterDraftAnalysisViewFragments {
                auto_revision_draft: None,
                candidate_draft: None,
            },
            ChapterAnalysisQualityFragments {
                quality_metrics: None,
                quality_metrics_summary: None,
            },
        );

        assert!(payload["analysis"]["created_at"].is_null());
        assert_eq!(payload["created_at"], "2026-05-17T12:30:45");
    }

    #[test]
    fn should_build_chapter_analysis_view_options_with_include_full_draft_flag() {
        let options = ChapterAnalysisViewOptions::new(true);
        let default_options = ChapterAnalysisViewOptions::default();

        assert_eq!(options, ChapterAnalysisViewOptions::new(true));
        assert_ne!(options, default_options);
    }
}
