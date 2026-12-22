//! PostgreSQL 模式下，任务行是状态与租约的唯一事实源。
use super::types::{TaskRecord, TaskStatus};
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DatabaseTransaction, DbErr, QueryResult,
    Statement, TransactionTrait,
};
use serde_json::Value;
use uuid::Uuid;

mod events;
pub use events::LiveSnapshot;

#[derive(Clone)]
pub struct SharedTasks {
    db: DatabaseConnection,
    owner: String,
}

fn sql<const N: usize>(query: &str, values: [sea_orm::Value; N]) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, query, values)
}

fn decode(row: &QueryResult) -> Result<TaskRecord, DbErr> {
    serde_json::from_value(row.try_get::<Value>("", "record")?)
        .map_err(|_| DbErr::Custom("invalid task record".into()))
}

fn encode(record: &TaskRecord) -> Result<Value, DbErr> {
    serde_json::to_value(record).map_err(|_| DbErr::Custom("invalid task record".into()))
}

fn may_replay(record: &TaskRecord, payload: &Value) -> bool {
    use super::catalog::{definition_for, TaskExecutor, TaskRecoveryPolicy};
    let Some(entry) = definition_for(&record.task_type) else {
        return false;
    };
    matches!(entry.policy, TaskRecoveryPolicy::Restartable)
        && matches!(
            entry.executor,
            TaskExecutor::PolishText
                | TaskExecutor::InspirationGenerateOptions
                | TaskExecutor::InspirationRefineOptions
                | TaskExecutor::InspirationQuickGenerate
        )
        && !contains_credentials(payload)
}

// 兼容允许扩展字段的旧请求，含连接凭据时仅在当前进程内执行。
fn contains_credentials(value: &Value) -> bool {
    match value {
        Value::Object(fields) => fields.iter().any(|(key, value)| {
            let key = key.to_ascii_lowercase().replace(['_', '-'], "");
            [
                "apikey",
                "password",
                "secret",
                "accesstoken",
                "refreshtoken",
                "authorization",
                "cookie",
                "credential",
                "bearer",
            ]
            .iter()
            .any(|k| key.contains(k))
                || key == "token"
                || contains_credentials(value)
        }),
        Value::Array(items) => items.iter().any(contains_credentials),
        _ => false,
    }
}

// 过期记录可能来自不兼容的旧版本。仅使用独立列重建失败提示，禁止重跑或阻塞后续领取。
fn unreadable_task(row: &QueryResult) -> Result<TaskRecord, DbErr> {
    let mut task = TaskRecord::new(
        row.try_get("", "task_id")?,
        row.try_get("", "task_type")?,
        row.try_get("", "user_id")?,
        row.try_get("", "project_id")?,
        "interactive".into(),
    );
    tracing::warn!(task_id = %task.task_id, "expired task record is unreadable");
    task.status = TaskStatus::Failed;
    task.message = "任务记录无法解析，请检查已有结果后重新发起任务".into();
    task.error = Some(task.message.clone());
    task.terminal_reason = Some("invalid_task_record".into());
    task.terminal_label = Some("任务记录异常".into());
    task.review_required = Some(true);
    task.can_resume = Some(false);
    task.completed_at = Some(task.updated_at);
    Ok(task)
}

pub enum Claim {
    Execute(SharedTasks, Box<TaskRecord>, Value),
    Interrupted,
}

impl SharedTasks {
    pub async fn connect(db: DatabaseConnection) -> Result<Self, DbErr> {
        const CHECK_TABLES: &str =
            "SELECT t.record,t.version,t.owner,t.lease_until,t.replay_payload,t.cursor_id,e.event
                FROM background_tasks t LEFT JOIN background_task_events e USING(task_id) LIMIT 0";
        const CHECK_ADMISSION_INDEX: &str = "EXPLAIN INSERT INTO background_tasks DEFAULT VALUES
            ON CONFLICT (user_id,project_id,task_type,fingerprint)
            WHERE lease_until IS NOT NULL AND fingerprint IS NOT NULL DO NOTHING";
        if db.get_database_backend() != DatabaseBackend::Postgres {
            return Err(DbErr::Custom("PostgreSQL required".into()));
        }
        db.query_all(sql(CHECK_TABLES, [])).await?;
        // EXPLAIN 只检查规划结果，部分唯一索引缺失时拒绝启动。
        db.query_all(sql(CHECK_ADMISSION_INDEX, [])).await?;
        Ok(Self {
            db,
            owner: Uuid::new_v4().to_string(),
        })
    }

    pub async fn begin(&self) -> Result<DatabaseTransaction, DbErr> {
        self.db.begin().await
    }

    // 跨实例串行化准入。锁随事务提交或回滚释放。
    pub async fn lock_admission(tx: &DatabaseTransaction) -> Result<(), DbErr> {
        tx.query_one(sql("SELECT pg_advisory_xact_lock(1297435989, 1)", []))
            .await?;
        Ok(())
    }

    pub async fn other_active(
        tx: &DatabaseTransaction,
        record: &TaskRecord,
    ) -> Result<super::capacity::Usage, DbErr> {
        let row = tx
            .query_one(sql(
                "SELECT count(*) AS total,
            count(*) FILTER (WHERE user_id=$1) AS personal,
            count(*) FILTER (WHERE user_id=$1 AND project_id=$2) AS project
            FROM background_tasks WHERE lease_until IS NOT NULL AND task_id<>$3",
                [
                    record.user_id.clone().into(),
                    record.project_id.clone().into(),
                    record.task_id.clone().into(),
                ],
            ))
            .await?
            .ok_or_else(|| DbErr::Custom("task usage unavailable".into()))?;
        Ok(super::capacity::Usage {
            global: row.try_get::<i64>("", "total")? as usize,
            user: row.try_get::<i64>("", "personal")? as usize,
            project: row.try_get::<i64>("", "project")? as usize,
        })
    }

    pub async fn active_count(&self) -> Result<i64, DbErr> {
        self.db
            .query_one(sql(
                "SELECT count(*) AS total FROM background_tasks WHERE lease_until IS NOT NULL",
                [],
            ))
            .await?
            .ok_or_else(|| DbErr::Custom("task count unavailable".into()))?
            .try_get("", "total")
    }

    pub async fn admit(
        &self,
        txn: &DatabaseTransaction,
        record: &TaskRecord,
        payload: &Value,
    ) -> Result<Option<TaskRecord>, DbErr> {
        const INSERT_TASK: &str =
            "INSERT INTO background_tasks(task_id,user_id,project_id,task_type,fingerprint,
                status,record,replay_payload,owner,lease_until)
                VALUES ($1,$2,$3,$4,$5,'pending',$6,$7,$8,clock_timestamp()+interval '30 seconds')
                ON CONFLICT (user_id,project_id,task_type,fingerprint)
                WHERE lease_until IS NOT NULL AND fingerprint IS NOT NULL DO NOTHING";
        const FIND_ACTIVE: &str = "SELECT record FROM background_tasks
            WHERE user_id=$1 AND project_id=$2 AND task_type=$3
            AND fingerprint=$4 AND lease_until IS NOT NULL FOR UPDATE";
        let replay = may_replay(record, payload).then(|| payload.clone());
        loop {
            let inserted = txn
                .execute(sql(
                    INSERT_TASK,
                    [
                        record.task_id.clone().into(),
                        record.user_id.clone().into(),
                        record.project_id.clone().into(),
                        record.task_type.clone().into(),
                        record.payload_fingerprint.clone().into(),
                        encode(record)?.into(),
                        replay.clone().into(),
                        self.owner.clone().into(),
                    ],
                ))
                .await?;
            if inserted.rows_affected() == 1 {
                return Ok(None);
            }
            if let Some(row) = txn
                .query_one(sql(
                    FIND_ACTIVE,
                    [
                        record.user_id.clone().into(),
                        record.project_id.clone().into(),
                        record.task_type.clone().into(),
                        record.payload_fingerprint.clone().into(),
                    ],
                ))
                .await?
            {
                return decode(&row).map(Some);
            }
            // 冲突行在两条语句之间进入终态，重新竞争唯一索引。
        }
    }

    pub async fn get(&self, id: &str) -> Result<Option<TaskRecord>, DbErr> {
        self.db
            .query_one(sql(
                "SELECT record FROM background_tasks WHERE task_id=$1",
                [id.into()],
            ))
            .await?
            .as_ref()
            .map(decode)
            .transpose()
    }

    pub async fn list(
        &self,
        user: &str,
        project: Option<&str>,
        statuses: Option<&[TaskStatus]>,
        active: bool,
        limit: usize,
    ) -> Result<Vec<TaskRecord>, DbErr> {
        const LIST_TASKS: &str = "SELECT record FROM background_tasks
                WHERE user_id=$1 AND ($2::text IS NULL OR project_id=$2)
                AND ($3::text IS NULL OR status=ANY(string_to_array($3,',')))
                AND (NOT $4 OR lease_until IS NOT NULL)
                ORDER BY updated_at DESC,task_id LIMIT $5";
        let filter = statuses.map(|states| {
            states
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
        });
        self.db
            .query_all(sql(
                LIST_TASKS,
                [
                    user.into(),
                    project.map(str::to_owned).into(),
                    filter.into(),
                    active.into(),
                    (limit as i64).into(),
                ],
            ))
            .await?
            .iter()
            .map(decode)
            .collect()
    }

    pub async fn owns(&self, id: &str) -> Result<bool, DbErr> {
        const OWNS_LEASE: &str = "SELECT 1 FROM background_tasks
                WHERE task_id=$1 AND owner=$2
                AND lease_until>clock_timestamp()";
        Ok(self
            .db
            .query_one(sql(OWNS_LEASE, [id.into(), self.owner.clone().into()]))
            .await?
            .is_some())
    }

    pub async fn renew(&self, id: &str) -> Result<bool, DbErr> {
        const RENEW_LEASE: &str =
            "UPDATE background_tasks SET lease_until=clock_timestamp()+interval '30 seconds'
                WHERE task_id=$1 AND owner=$2 AND lease_until>clock_timestamp()";
        Ok(self
            .db
            .execute(sql(RENEW_LEASE, [id.into(), self.owner.clone().into()]))
            .await?
            .rows_affected()
            == 1)
    }

    pub async fn update(
        &self,
        id: &str,
        worker: bool,
        predicate: impl FnOnce(&TaskRecord) -> bool,
        apply: impl FnOnce(&mut TaskRecord),
    ) -> Result<Option<TaskRecord>, DbErr> {
        const UPDATE_TASK: &str = "UPDATE background_tasks SET record=$2,status=$3,
                version=version+1,updated_at=clock_timestamp(),
                lease_until=CASE WHEN $4 THEN NULL ELSE lease_until END,
                replay_payload=CASE WHEN $4 THEN NULL ELSE replay_payload END
                WHERE task_id=$1 AND (NOT $5 OR (owner=$6 AND lease_until>clock_timestamp()))";
        let tx = self.begin().await?;
        let Some(row) = tx
            .query_one(sql(
                "SELECT record FROM background_tasks WHERE task_id=$1 FOR UPDATE",
                [id.into()],
            ))
            .await?
        else {
            return Ok(None);
        };
        let mut record = decode(&row)?;
        if !predicate(&record) {
            return Ok(None);
        }
        apply(&mut record);
        let changed = tx
            .execute(sql(
                UPDATE_TASK,
                [
                    id.into(),
                    encode(&record)?.into(),
                    record.status.to_string().into(),
                    record.status.is_terminal().into(),
                    worker.into(),
                    self.owner.clone().into(),
                ],
            ))
            .await?;
        tx.commit().await?;
        Ok((changed.rows_affected() == 1).then_some(record))
    }

    pub async fn claim(&self) -> Result<Option<Claim>, DbErr> {
        const LOCK_EXPIRED: &str =
            "SELECT task_id,task_type,user_id,project_id,record,replay_payload
                FROM background_tasks
                WHERE lease_until<=clock_timestamp()
                ORDER BY lease_until LIMIT 1
                FOR UPDATE SKIP LOCKED";
        const REQUEUE: &str = "UPDATE background_tasks SET record=$2,status='pending',version=version+1,
            owner=$3,updated_at=clock_timestamp(),lease_until=clock_timestamp()+interval '30 seconds'
            WHERE task_id=$1";
        const INTERRUPT: &str =
            "UPDATE background_tasks SET record=$2,status='failed',version=version+1,
            lease_until=NULL,replay_payload=NULL,updated_at=clock_timestamp() WHERE task_id=$1";
        let tx = self.begin().await?;
        let Some(row) = tx.query_one(sql(LOCK_EXPIRED, [])).await? else {
            return Ok(None);
        };
        let raw: Value = row.try_get("", "record")?;
        let mut record = match serde_json::from_value::<TaskRecord>(raw) {
            Ok(record) => record,
            Err(_) => unreadable_task(&row)?,
        };
        let payload: Option<Value> = row.try_get("", "replay_payload")?;
        let claim = if let Some(payload) =
            payload.filter(|p| record.status.is_active() && may_replay(&record, p))
        {
            // 同一进程也可能再次领取，每轮必须更换令牌，禁止旧 future 提交。
            let next = Self {
                db: self.db.clone(),
                owner: Uuid::new_v4().to_string(),
            };
            tx.execute(sql(
                "DELETE FROM background_task_events WHERE task_id=$1",
                [record.task_id.clone().into()],
            ))
            .await?;
            record.status = TaskStatus::Pending;
            record.started_at = None;
            record.progress = 0;
            record.updated_at = chrono::Utc::now();
            record.message = "任务已重新排队".into();
            tx.execute(sql(
                REQUEUE,
                [
                    record.task_id.clone().into(),
                    encode(&record)?.into(),
                    next.owner.clone().into(),
                ],
            ))
            .await?;
            Claim::Execute(next, Box::new(record), payload)
        } else {
            if record.status.is_active() {
                super::recovery::project_orphan(&mut record);
            }
            tx.execute(sql(
                INTERRUPT,
                [record.task_id.clone().into(), encode(&record)?.into()],
            ))
            .await?;
            Claim::Interrupted
        };
        tx.commit().await?;
        Ok(Some(claim))
    }

    pub async fn prune(&self) -> Result<(), DbErr> {
        const TRIM_EVENTS: &str = "DELETE FROM background_task_events
            WHERE created_at<clock_timestamp()-interval '60 seconds'";
        const TRIM_TASKS: &str = "DELETE FROM background_tasks WHERE lease_until IS NULL AND
            (updated_at<clock_timestamp()-interval '2 hours' OR task_id IN
                (SELECT task_id FROM background_tasks WHERE lease_until IS NULL
                 ORDER BY updated_at DESC,task_id
                 OFFSET (SELECT greatest(0,2000-count(*))
                         FROM background_tasks WHERE lease_until IS NOT NULL)))";
        self.db.execute(sql(TRIM_EVENTS, [])).await?;
        self.db.execute(sql(TRIM_TASKS, [])).await?;
        Ok(())
    }
}
