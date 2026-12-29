use chrono::NaiveDateTime;
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, DatabaseTransaction, EntityTrait,
    FromQueryResult, IdenStatic, JoinType, QueryFilter, QueryResult, QuerySelect, QueryTrait,
    Select, SelectA, SelectB, Statement,
};
use serde_json::{json, Value};

use super::{load_owned_task, owned_task_query, LoadOwnedBatchGenerationTaskError};
use crate::models::{analysis_task, batch_generation_snapshot, batch_generation_task};
use crate::services::chapters::batch_generation::runtime_state::chapter_commit::AnalysisAttemptKey;
use crate::services::chapters::batch_generation::task_payload_base::build_batch_generation_status_task_payload_from_task_and_snapshot_projection;
use crate::services::chapters::task_status::ChapterTaskStatus;

pub(crate) fn build_batch_generation_owned_task_read_state_owner_contract() -> Value {
    json!({
        "owner": "chapter_batch_generation_read_context_service::owned_task_read_state_owner",
        "scope": "owned_task_sources_read_state_and_status_payload",
        "python_source_map": [],
        "rust_owner_map": [
            "backend-rs/src/services/chapters/batch_generation/read_context.rs",
            "backend-rs/src/services/chapters/batch_generation/read_context/owned_task_read_state_owner.rs",
            "backend-rs/src/services/chapters/generation/runtime/snapshot_persistence_owner.rs",
            "backend-rs/src/services/chapters/batch_generation/task_payload_base.rs",
            "backend-rs/src/api/chapters/batch_generation.rs",
            "backend-rs/src/api/system/health.rs"
        ],
        "behavior_contract": {
            "owned_source_entrypoints": [
                "load_owned_task",
                "load_owned_batch_generation_task_sources"
            ],
            "owned_read_state_entrypoints": [
                "load_owned_batch_generation_task_read_state"
            ],
            "status_payload_entrypoints": [
                "build_owned_batch_generation_status_payload_from_read_state",
                "load_owned_batch_generation_status_payload"
            ],
            "error_contracts": [
                "LoadOwnedBatchGenerationTaskError",
                "LoadOwnedBatchGenerationTaskSourcesError"
            ],
            "snapshot_dependency": [
                "load_chapter_generation_snapshot"
            ]
        },
        "active_consumers": [
            "chapter_batch_generation_read_context_service",
            "chapter_batch_generation_resume_task_command_service",
            "chapter_batch_generation_runtime_state_service",
            "chapter_batch_generation"
        ],
        "validation_boundary": [
            "cargo test chapter_batch_generation_read_context_service",
            "cargo test chapter_batch_generation_runtime_state_service",
            "cargo test api::system::health",
            "cargo check"
        ],
        "service_runtime_closeout_status": {
            "owner_profile": "phase5-batch-generation-owner",
            "batch_generation_manifest_probe_count": 11,
            "rust_manifest_probe_count": 11,
            "python_fallback_probe_count": 0,
            "owned_sources_owner": "load_owned_batch_generation_task_sources",
            "owned_read_state_owner": "load_owned_batch_generation_task_read_state",
            "status_payload_owner": "load_owned_batch_generation_status_payload",
            "source_map_closeout_ready": true,
            "physical_python_closeout_completed": true,
            "remaining_cutover_gate": "batch-generation read-context source-map package deleted; surviving Python closeout work is now limited to separate shared runtime/projection source-map packages",
            "status": "rust_batch_generation_owned_read_state_owner_source_map_deleted"
        },
        "rollback_boundary": {
            "source_map_policy": "batch_generation_read_context_owner_is_rust_only_and_surviving_python_query_status_surfaces_are_tracked_by_external_shared_runtime_projection_contracts",
            "status_payload_shape": [
                "batch_id",
                "checkpoint",
                "active_story_repair_payload",
                "candidate_gateway"
            ]
        }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoadOwnedBatchGenerationTaskSourcesError {
    Task(LoadOwnedBatchGenerationTaskError),
    Snapshot(String),
}

impl LoadOwnedBatchGenerationTaskSourcesError {
    pub(super) fn into_message(self) -> String {
        match self {
            Self::Task(LoadOwnedBatchGenerationTaskError::TaskNotFound) => {
                "Generation task no longer available".into()
            }
            Self::Task(LoadOwnedBatchGenerationTaskError::Internal(error))
            | Self::Snapshot(error) => error,
        }
    }
}

impl From<LoadOwnedBatchGenerationTaskSourcesError> for LoadOwnedBatchGenerationTaskError {
    fn from(error: LoadOwnedBatchGenerationTaskSourcesError) -> Self {
        match error {
            LoadOwnedBatchGenerationTaskSourcesError::Task(error) => error,
            LoadOwnedBatchGenerationTaskSourcesError::Snapshot(error) => Self::Internal(error),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct OwnedBatchGenerationTaskSources {
    task: batch_generation_task::Model,
    snapshot: Option<batch_generation_snapshot::Model>,
}

#[derive(Debug, Clone)]
pub(crate) struct OwnedBatchGenerationTaskReadState {
    task: batch_generation_task::Model,
    snapshot: Option<batch_generation_snapshot::Model>,
}

// 每个任务至多一个快照（迁移中的 UNIQUE(batch_task_id)）。同一条语句保留无快照的旧任务。
pub(super) fn task_snapshot_query(
    db: &impl ConnectionTrait,
    query: Select<batch_generation_task::Entity>,
) -> Statement {
    let relation = batch_generation_snapshot::Entity::belongs_to(batch_generation_task::Entity)
        .from(batch_generation_snapshot::Column::BatchTaskId)
        .to(batch_generation_task::Column::Id)
        .into();
    query
        .join_rev(JoinType::LeftJoin, relation)
        .select_also(batch_generation_snapshot::Entity)
        .build(db.get_database_backend())
}

// 同章可能同时有多个分析任务。每份快照只解码一次，错误也只交给可能关联的子任务。
pub(in crate::services::chapters) struct BatchAnalysisHeartbeat {
    user_id: String,
    project_id: String,
    chapter_id: String,
    started_at: Result<NaiveDateTime, sea_orm::DbErr>,
    snapshot:
        Result<Option<batch_generation_snapshot::Model>, LoadOwnedBatchGenerationTaskSourcesError>,
}

/// 前台已锁分析行，不能反向锁批次。后台按整页子任务一次读取批次及快照。
pub(in crate::services::chapters) async fn load_analysis_heartbeats<'a>(
    txn: &DatabaseTransaction,
    children: impl IntoIterator<Item = &'a analysis_task::Model>,
) -> Result<Vec<BatchAnalysisHeartbeat>, sea_orm::DbErr> {
    use batch_generation_task::Column;
    let keys = children
        .into_iter()
        .map(|child| (&child.user_id, &child.project_id, &child.chapter_id))
        .collect::<std::collections::BTreeSet<_>>();
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let mut scopes = Condition::any();
    for (user_id, project_id, chapter_id) in keys {
        scopes = scopes.add(
            Condition::all()
                .add(Column::UserId.eq(user_id))
                .add(Column::ProjectId.eq(project_id))
                .add(Column::CurrentChapterId.eq(chapter_id)),
        );
    }
    let query = batch_generation_task::Entity::find()
        .filter(scopes)
        .filter(Column::Status.eq(ChapterTaskStatus::RUNNING))
        .filter(Column::StartedAt.is_not_null());
    let rows = txn.query_all(task_snapshot_query(txn, query)).await?;
    let prefix = SelectA.as_str();
    rows.into_iter()
        .map(|row| {
            Ok(BatchAnalysisHeartbeat {
                user_id: row.try_get(prefix, "user_id")?,
                project_id: row.try_get(prefix, "project_id")?,
                chapter_id: row.try_get(prefix, "current_chapter_id")?,
                started_at: row.try_get(prefix, "started_at"),
                snapshot: OwnedBatchGenerationTaskSources::from_row(&row)
                    .map(|sources| sources.snapshot),
            })
        })
        .collect()
}

pub(in crate::services::chapters) fn has_recent_analysis_heartbeat(
    batches: &[BatchAnalysisHeartbeat],
    child: &analysis_task::Model,
    cutoff: NaiveDateTime,
    now: NaiveDateTime,
) -> Result<bool, sea_orm::DbErr> {
    let Some(started) = child.started_at else {
        return Ok(false);
    };
    for batch in batches {
        if batch.chapter_id != child.chapter_id
            || batch.project_id != child.project_id
            || batch.user_id != child.user_id
        {
            continue;
        }
        // SQLite 旧时间文本可能多出末尾零。按实际时间排除后续轮次及其快照错误。
        let parent_start = batch
            .started_at
            .as_ref()
            .map_err(|e| sea_orm::DbErr::Custom(e.to_string()))?;
        if *parent_start > started {
            continue;
        }
        let Some(snapshot) = batch
            .snapshot
            .as_ref()
            .map_err(|e| sea_orm::DbErr::Custom(e.clone().into_message()))?
        else {
            continue;
        };
        // 启动检查点先于子任务领取，单凭它不能续期。只认可领取之后的快照活动。
        if snapshot
            .updated_at
            .is_some_and(|at| at > started && at >= cutoff && at <= now)
            && AnalysisAttemptKey::is_open_child(snapshot, child)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

impl OwnedBatchGenerationTaskSources {
    pub(super) fn from_row(
        row: &QueryResult,
    ) -> Result<Self, LoadOwnedBatchGenerationTaskSourcesError> {
        use LoadOwnedBatchGenerationTaskSourcesError::{Snapshot, Task};
        let task = batch_generation_task::Model::from_query_result(row, SelectA.as_str())
            .map_err(|e| Task(LoadOwnedBatchGenerationTaskError::Internal(e.to_string())))?;
        // SeaORM 1.x 的可选实体解码会吞掉格式错误。只允许左连接的空主键表示快照不存在。
        let snapshot_id: Option<String> = row
            .try_get(SelectB.as_str(), "id")
            .map_err(|e| Snapshot(e.to_string()))?;
        let snapshot = snapshot_id
            .map(|_| batch_generation_snapshot::Model::from_query_result(row, SelectB.as_str()))
            .transpose()
            .map_err(|e| Snapshot(e.to_string()))?;
        Ok(Self { task, snapshot })
    }

    pub(crate) fn into_parts(
        self,
    ) -> (
        batch_generation_task::Model,
        Option<batch_generation_snapshot::Model>,
    ) {
        (self.task, self.snapshot)
    }

    #[cfg(test)]
    pub(crate) fn from_parts(
        task: batch_generation_task::Model,
        snapshot: Option<batch_generation_snapshot::Model>,
    ) -> Self {
        Self { task, snapshot }
    }

    #[cfg(test)]
    pub(crate) fn task(&self) -> &batch_generation_task::Model {
        &self.task
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Option<&batch_generation_snapshot::Model> {
        self.snapshot.as_ref()
    }
}

impl OwnedBatchGenerationTaskReadState {
    pub(crate) fn into_parts(
        self,
    ) -> (
        batch_generation_task::Model,
        Option<batch_generation_snapshot::Model>,
    ) {
        (self.task, self.snapshot)
    }

    pub(super) fn from_parts(
        task: batch_generation_task::Model,
        snapshot: Option<batch_generation_snapshot::Model>,
    ) -> Self {
        Self { task, snapshot }
    }

    pub(crate) fn task(&self) -> &batch_generation_task::Model {
        &self.task
    }

    #[cfg(test)]
    pub(crate) fn snapshot(&self) -> Option<&batch_generation_snapshot::Model> {
        self.snapshot.as_ref()
    }
}

pub(crate) async fn load_owned_batch_generation_task_sources(
    db: &DatabaseConnection,
    batch_id: &str,
    user_id: &str,
) -> Result<OwnedBatchGenerationTaskSources, LoadOwnedBatchGenerationTaskSourcesError> {
    use LoadOwnedBatchGenerationTaskSourcesError::{Snapshot, Task};
    let query = task_snapshot_query(db, owned_task_query(batch_id, user_id));
    match db.query_one(query).await {
        Ok(Some(row)) => OwnedBatchGenerationTaskSources::from_row(&row),
        Ok(None) => Err(Task(LoadOwnedBatchGenerationTaskError::TaskNotFound)),
        Err(error) => {
            // 仅在联合查询失败时区分任务访问错误与快照表错误，不拼接二次读取的数据。
            load_owned_task(db, batch_id, user_id).await.map_err(Task)?;
            Err(Snapshot(error.to_string()))
        }
    }
}

pub(crate) async fn load_owned_batch_generation_task_read_state(
    db: &DatabaseConnection,
    batch_id: &str,
    user_id: &str,
) -> Result<OwnedBatchGenerationTaskReadState, LoadOwnedBatchGenerationTaskError> {
    let (task, snapshot) = load_owned_batch_generation_task_sources(db, batch_id, user_id)
        .await?
        .into_parts();
    let (state, _) = super::task_recovery_owner::recover_generation_task_if_needed_with_snapshot(
        db, task, snapshot,
    )
    .await
    .map_err(LoadOwnedBatchGenerationTaskError::Internal)?;
    Ok(state)
}

pub(crate) fn build_owned_batch_generation_status_payload_from_read_state(
    read_state: OwnedBatchGenerationTaskReadState,
) -> Value {
    let (task, snapshot) = read_state.into_parts();
    let workflow_runtime_state = snapshot
        .as_ref()
        .and_then(|item| item.workflow_runtime_state.clone());

    build_batch_generation_status_task_payload_from_task_and_snapshot_projection(
        &task,
        snapshot.as_ref(),
        workflow_runtime_state.as_ref(),
    )
}

pub(crate) async fn load_owned_batch_generation_status_payload(
    db: &DatabaseConnection,
    batch_id: &str,
    user_id: &str,
) -> Result<Value, LoadOwnedBatchGenerationTaskError> {
    Ok(build_owned_batch_generation_status_payload_from_read_state(
        load_owned_batch_generation_task_read_state(db, batch_id, user_id).await?,
    ))
}
