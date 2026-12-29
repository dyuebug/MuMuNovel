use crate::services::chapters::access::LoadAccessibleChapterError;
use chrono::NaiveDateTime;
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseBackend, DatabaseConnection, EntityTrait,
    QueryFilter, Set,
};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::models::{analysis_task, chapter_draft_attempt, generation_history};
use crate::services::chapters::draft::history::load_recent_generation_histories;
use crate::services::chapters::draft::source::load_candidate_draft_attempt;

#[derive(Debug)]
pub enum CreateChapterAnalysisTaskError {
    ChapterEmpty,
    ProjectMissing,
    Internal(String),
}

#[derive(Debug)]
pub enum ChapterAnalysisQueryContextError {
    Chapter(LoadAccessibleChapterError),
    Internal(String),
}

pub type LoadAnalysisTaskStatusError = ChapterAnalysisQueryContextError;

pub enum CandidateDraftError {
    NotFound,
    PreviewOnly,
    EmptyContent,
    WorkflowMetaText,
    Stale,
    Internal(String),
}

pub enum AutoRevisionDraftError {
    NotFound,
    EmptyContent,
    WorkflowMetaText,
    Stale,
    Internal(String),
}

pub struct ChapterAnalysisReadContext {
    pub candidate_attempt: Option<chapter_draft_attempt::Model>,
    pub histories: Vec<generation_history::Model>,
}

pub async fn load_chapter_analysis_read_context(
    db: &DatabaseConnection,
    chapter_id: &str,
) -> Result<ChapterAnalysisReadContext, String> {
    let candidate_attempt = load_candidate_draft_attempt(db, chapter_id, None)
        .await
        .map_err(|error| error.to_string())?;

    let histories = load_recent_generation_histories(db, chapter_id, 30)
        .await
        .map_err(|error| error.to_string())?;

    Ok(ChapterAnalysisReadContext {
        candidate_attempt,
        histories,
    })
}

#[derive(Clone, Copy)]
pub(crate) struct AnalysisTaskClaim<'a> {
    pub id: &'a str,
    pub started_at: NaiveDateTime,
}

impl<'a> TryFrom<&'a analysis_task::Model> for AnalysisTaskClaim<'a> {
    type Error = &'static str;

    fn try_from(task: &'a analysis_task::Model) -> Result<Self, Self::Error> {
        Ok(Self {
            id: &task.id,
            started_at: task
                .started_at
                .ok_or(AnalysisTaskStage::STATE_CHANGED_ERROR)?,
        })
    }
}

#[derive(Clone, Copy)]
pub(crate) struct AnalysisTaskIdentity<'a> {
    pub task_id: &'a str,
    pub user_id: &'a str,
    pub project_id: &'a str,
    pub chapter_id: &'a str,
}

fn exact_task_time(
    db: &impl ConnectionTrait,
    column: analysis_task::Column,
    at: NaiveDateTime,
) -> Condition {
    let exact = Condition::any().add(column.eq(at));
    // SQLite 旧记录固定六位小数，SQLx 对整秒和整毫秒省略末尾的零。
    // 只为这两种情况补充等值文本，不能截断更精细的领取时间。
    if db.get_database_backend() == DatabaseBackend::Sqlite
        && at
            .and_utc()
            .timestamp_subsec_nanos()
            .is_multiple_of(1_000_000)
    {
        return exact.add(column.eq(at.format("%F %T%.6f").to_string()));
    }
    exact
}

impl AnalysisTaskIdentity<'_> {
    pub(in crate::services::chapters) fn condition(self) -> sea_orm::Condition {
        use analysis_task::Column;
        sea_orm::Condition::all()
            .add(Column::Id.eq(self.task_id))
            .add(Column::UserId.eq(self.user_id))
            .add(Column::ProjectId.eq(self.project_id))
            .add(Column::ChapterId.eq(self.chapter_id))
    }

    pub(crate) fn running_condition(
        self,
        db: &impl ConnectionTrait,
        started_at: NaiveDateTime,
    ) -> Condition {
        use analysis_task::Column;
        self.condition()
            .add(Column::Status.eq("running"))
            .add(exact_task_time(db, Column::StartedAt, started_at))
    }
}

impl<'a> From<&'a analysis_task::Model> for AnalysisTaskIdentity<'a> {
    fn from(task: &'a analysis_task::Model) -> Self {
        Self {
            task_id: &task.id,
            user_id: &task.user_id,
            project_id: &task.project_id,
            chapter_id: &task.chapter_id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AnalysisTaskStage {
    Running,
    Completed(NaiveDateTime),
    Failed(NaiveDateTime),
    StartTimedOut(NaiveDateTime),
}

impl AnalysisTaskStage {
    pub(crate) const STATE_CHANGED_ERROR: &'static str = "chapter_analysis_task_state_changed";

    fn status(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Completed(_) => "completed",
            Self::Failed(_) | Self::StartTimedOut(_) => "failed",
        }
    }

    // 只设置本次迁移负责的列，终态保留领取时间和最后一次模型心跳。
    fn changes(self, now: NaiveDateTime, error: Option<String>) -> analysis_task::ActiveModel {
        let mut row = analysis_task::ActiveModel {
            status: Set(self.status().into()),
            error_message: Set(None),
            ..Default::default()
        };
        match self {
            Self::Running => {
                row.progress = Set(10);
                row.started_at = Set(Some(now));
                row.heartbeat_at = Set(None);
            }
            Self::Completed(_) => {
                row.progress = Set(100);
                row.completed_at = Set(Some(now));
            }
            Self::Failed(_) | Self::StartTimedOut(_) => {
                row.progress = Set(0);
                row.error_message = Set(error);
                row.completed_at = Set(Some(now));
            }
        }
        row
    }
}

pub(crate) fn build_analysis_task_active_model(
    chapter_id: &str,
    user_id: &str,
    project_id: &str,
    now: NaiveDateTime,
) -> analysis_task::ActiveModel {
    analysis_task::ActiveModel {
        id: Set(Uuid::new_v4().to_string()),
        chapter_id: Set(chapter_id.to_string()),
        user_id: Set(user_id.to_string()),
        project_id: Set(project_id.to_string()),
        status: Set("pending".into()),
        progress: Set(0),
        error_message: Set(None),
        created_at: Set(Some(now)),
        started_at: Set(None),
        heartbeat_at: Set(None),
        completed_at: Set(None),
    }
}

pub(crate) async fn apply_analysis_task_state_by_id<C>(
    db: &C,
    task: AnalysisTaskIdentity<'_>,
    stage: AnalysisTaskStage,
    error_message: Option<String>,
    now: NaiveDateTime,
) -> Result<Option<analysis_task::Model>, sea_orm::DbErr>
where
    C: ConnectionTrait,
{
    use analysis_task::Column;
    let condition = match stage {
        AnalysisTaskStage::Running => task.condition().add(Column::Status.eq("pending")),
        AnalysisTaskStage::Failed(start) | AnalysisTaskStage::Completed(start) => {
            task.running_condition(db, start)
        }
        AnalysisTaskStage::StartTimedOut(created) => task
            .condition()
            .add(Column::Status.eq("pending"))
            .add(exact_task_time(db, Column::CreatedAt, created)),
    };
    let update = analysis_task::Entity::update_many()
        .set(stage.changes(now, error_message))
        .filter(condition)
        .exec(db)
        .await?;
    if update.rows_affected != 1 {
        return Ok(None);
    }
    analysis_task::Entity::find()
        .filter(task.condition())
        .filter(Column::Status.eq(stage.status()))
        .one(db)
        .await
}

#[allow(dead_code)]
pub(crate) fn build_chapter_analysis_service_owner_contract() -> Value {
    json!({
        "owner": "chapter_analysis_service",
        "scope": "chapter_analysis_task_state_read_context_and_draft_source_handoff",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/analysis/analyze.rs",
            "backend-rs/src/services/chapters/analysis/runtime.rs",
            "backend-rs/src/services/chapters/draft/source.rs",
            "backend-rs/src/services/chapters/draft/history.rs"
        ],
        "behavior_contract": {
            "task_create_status": "pending",
            "task_running_status": "running",
            "task_completed_status": "completed",
            "task_failed_status": "failed",
            "read_context_sources": [
                "latest candidate draft attempt",
                "recent generation histories"
            ],
            "candidate_draft_errors": [
                "NotFound",
                "PreviewOnly",
                "EmptyContent",
                "WorkflowMetaText",
                "Stale"
            ],
            "auto_revision_errors": [
                "NotFound",
                "EmptyContent",
                "WorkflowMetaText",
                "Stale"
            ]
        },
        "service_runtime_closeout_status": {
            "owner_profile": "phase5-chapter-analysis-owner",
            "chapter_analysis_manifest_probe_count": 8,
            "rust_manifest_probe_count": 8,
            "python_fallback_probe_count": 0,
            "task_state_owner": "chapter_analysis_service",
            "draft_read_context_owner": "chapter_analysis_service",
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "chapter-analysis task query/status source-map package deleted; chapter generation history source-map review is also closed out",
            "status": "rust_service_runtime_owner_with_deleted_python_source_map"
        },
        "rollback_boundary": {
            "python_source_map_retained": false,
            "approval_required_before_python_edit": false
        }
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use sea_orm::{
        ActiveModelTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, EntityTrait,
        Schema, Set,
    };

    use super::{
        apply_analysis_task_state_by_id, build_analysis_task_active_model,
        build_chapter_analysis_service_owner_contract, AnalysisTaskStage,
    };
    use crate::models::analysis_task;

    fn build_task(id: &str, status: &str) -> analysis_task::Model {
        analysis_task::Model {
            id: id.to_string(),
            chapter_id: "chapter-1".to_string(),
            user_id: "user-1".to_string(),
            project_id: "project-1".to_string(),
            status: status.to_string(),
            progress: 0,
            error_message: Some("old error".to_string()),
            created_at: None,
            started_at: None,
            heartbeat_at: None,
            completed_at: None,
        }
    }

    async fn setup_analysis_task_db() -> DatabaseConnection {
        let db = Database::connect("sqlite::memory:")
            .await
            .expect("connect analysis task SQLite memory database");
        let builder = DbBackend::Sqlite;
        let schema = Schema::new(builder);
        db.execute(builder.build(&schema.create_table_from_entity(analysis_task::Entity)))
            .await
            .expect("create analysis tasks table");
        db
    }

    #[test]
    fn analysis_changes_only_write_stage_owned_fields() {
        use sea_orm::ActiveValue::NotSet;
        let now = chrono::NaiveDateTime::default();
        let running = AnalysisTaskStage::Running.changes(now, None);
        assert_eq!(running.status, Set("running".into()));
        assert_eq!(running.progress, Set(10));
        assert_eq!(running.error_message, Set(None));
        assert_eq!(running.started_at, Set(Some(now)));
        assert_eq!(running.heartbeat_at, Set(None));
        assert_eq!(running.created_at, NotSet);
        assert_eq!(running.completed_at, NotSet);
        for stage in [
            AnalysisTaskStage::Failed(now),
            AnalysisTaskStage::StartTimedOut(now),
        ] {
            let failed = stage.changes(now, Some("timeout".into()));
            assert_eq!(failed.status, Set("failed".into()));
            assert_eq!(failed.progress, Set(0));
            assert_eq!(failed.error_message, Set(Some("timeout".into())));
            assert_eq!(failed.completed_at, Set(Some(now)));
            assert_eq!(failed.started_at, NotSet);
            assert_eq!(failed.heartbeat_at, NotSet);
        }
    }

    #[test]
    fn should_publish_chapter_analysis_service_owner_contract() {
        let contract = build_chapter_analysis_service_owner_contract();

        assert_eq!(contract["owner"], "chapter_analysis_service");
        assert_eq!(
            contract["behavior_contract"]["task_create_status"],
            "pending"
        );
        assert_eq!(
            contract["behavior_contract"]["task_completed_status"],
            "completed"
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["owner_profile"],
            "phase5-chapter-analysis-owner"
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["chapter_analysis_manifest_probe_count"],
            8
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["python_fallback_probe_count"],
            0
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["source_map_closeout_ready"],
            true
        );
        assert_eq!(
            contract["service_runtime_closeout_status"]["physical_python_closeout_completed"],
            true
        );
    }

    #[test]
    fn should_build_analysis_task_active_model_with_pending_defaults() {
        let now = NaiveDate::from_ymd_opt(2026, 5, 21)
            .expect("valid date")
            .and_hms_opt(1, 10, 0)
            .expect("valid time");
        let active = build_analysis_task_active_model("chapter-9", "user-9", "project-9", now);

        assert_eq!(active.chapter_id, Set("chapter-9".to_string()));
        assert_eq!(active.user_id, Set("user-9".to_string()));
        assert_eq!(active.project_id, Set("project-9".to_string()));
        assert_eq!(active.status, Set("pending".to_string()));
        assert_eq!(active.progress, Set(0));
        assert_eq!(active.error_message, Set(None));
        assert_eq!(active.created_at, Set(Some(now)));
        assert_eq!(active.started_at, Set(None));
        assert_eq!(active.heartbeat_at, Set(None));
        assert_eq!(active.completed_at, Set(None));
    }

    #[test]
    fn should_apply_analysis_task_state() {
        let now = NaiveDate::from_ymd_opt(2026, 5, 21)
            .expect("valid date")
            .and_hms_opt(1, 12, 0)
            .expect("valid time");
        let active = AnalysisTaskStage::Completed(now).changes(now, None);
        assert_eq!(active.started_at, sea_orm::ActiveValue::NotSet);
        assert_eq!(active.heartbeat_at, sea_orm::ActiveValue::NotSet);
        assert_eq!(active.status, Set("completed".to_string()));
        assert_eq!(active.progress, Set(100));
        assert_eq!(active.error_message, Set(None));
        assert_eq!(active.completed_at, Set(Some(now)));
    }

    #[tokio::test]
    async fn should_apply_only_legal_analysis_task_transitions_atomically() {
        let db = setup_analysis_task_db().await;
        let now = NaiveDate::from_ymd_opt(2026, 8, 10)
            .expect("valid date")
            .and_hms_opt(10, 0, 0)
            .expect("valid time");

        let mut pending: analysis_task::ActiveModel = build_task("task-running", "pending").into();
        pending.heartbeat_at = Set(Some(now));
        let pending = pending.insert(&db).await.expect("insert pending task");
        let running = apply_analysis_task_state_by_id(
            &db,
            (&pending).into(),
            AnalysisTaskStage::Running,
            None,
            now,
        )
        .await
        .expect("mark task running")
        .expect("pending task should become running");
        assert_eq!(running.status, "running");
        assert_eq!(running.heartbeat_at, None);

        let completed = apply_analysis_task_state_by_id(
            &db,
            (&running).into(),
            AnalysisTaskStage::Completed(now),
            None,
            now,
        )
        .await
        .expect("mark task completed")
        .expect("running task should become completed");
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.progress, 100);

        for terminal_status in ["failed", "cancelled"] {
            let task_id = format!("task-{terminal_status}");
            let terminal: analysis_task::ActiveModel = build_task(&task_id, terminal_status).into();
            let terminal = terminal.insert(&db).await.expect("insert terminal task");
            let rejected = apply_analysis_task_state_by_id(
                &db,
                (&terminal).into(),
                AnalysisTaskStage::Completed(now),
                None,
                now,
            )
            .await
            .expect("terminal completion check");
            assert!(rejected.is_none());
            assert_eq!(
                analysis_task::Entity::find_by_id(&task_id)
                    .one(&db)
                    .await
                    .expect("load terminal task")
                    .expect("terminal task exists")
                    .status,
                terminal_status
            );
        }
    }

    #[tokio::test]
    async fn analysis_timeout_write_rejects_a_superseded_sample() {
        let db = setup_analysis_task_db().await;
        let now = chrono::Utc::now().naive_utc();
        let old = now - chrono::Duration::minutes(20);
        let queued = AnalysisTaskStage::StartTimedOut(old);
        for (id, status, created, started, stage) in [
            ("requeued", "pending", now, None, queued),
            ("claimed", "running", old, Some(now), queued),
            (
                "restarted",
                "running",
                old,
                Some(now),
                AnalysisTaskStage::Failed(old),
            ),
        ] {
            let mut row = build_task(id, status);
            row.created_at = Some(created);
            row.started_at = started;
            let saved = analysis_task::ActiveModel::from(row)
                .insert(&db)
                .await
                .unwrap();
            let stale = apply_analysis_task_state_by_id(
                &db,
                (&saved).into(),
                stage,
                Some("stale timeout".into()),
                now,
            )
            .await
            .unwrap();
            assert!(stale.is_none(), "{id}");
            assert_eq!(
                analysis_task::Entity::find_by_id(id)
                    .one(&db)
                    .await
                    .unwrap(),
                Some(saved)
            );
        }
    }

    #[tokio::test]
    async fn should_keep_pending_and_running_failure_paths_compatible() {
        let db = setup_analysis_task_db().await;
        let now = NaiveDate::from_ymd_opt(2026, 8, 10)
            .expect("valid date")
            .and_hms_opt(10, 5, 0)
            .expect("valid time");

        for (task_id, initial_status, stage, message) in [
            (
                "task-provider-failed",
                "running",
                AnalysisTaskStage::Failed(now),
                "provider failed",
            ),
            (
                "task-start-timeout",
                "pending",
                AnalysisTaskStage::StartTimedOut(now),
                "start timeout",
            ),
            (
                "task-run-timeout",
                "running",
                AnalysisTaskStage::Failed(now),
                "run timeout",
            ),
        ] {
            let mut active: analysis_task::ActiveModel = build_task(task_id, initial_status).into();
            active.created_at = Set(Some(now));
            if initial_status == "running" {
                active.started_at = Set(Some(now));
            }
            let active = active.insert(&db).await.expect("insert active task");
            let failed = apply_analysis_task_state_by_id(
                &db,
                (&active).into(),
                stage,
                Some(message.to_string()),
                now,
            )
            .await
            .expect("mark active task failed")
            .expect("active task should become failed");
            assert_eq!(failed.status, "failed");
            assert_eq!(failed.error_message.as_deref(), Some(message));
        }
    }
}
