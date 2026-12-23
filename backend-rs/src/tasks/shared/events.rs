use super::{decode, sql, DbErr, SharedTasks, Value};
use crate::tasks::types::{TaskEvent, TaskRecord};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use std::sync::Arc;
use tokio::sync::broadcast;

pub(super) fn listen(db: &DatabaseConnection) -> Arc<broadcast::Sender<String>> {
    let sender = Arc::new(broadcast::channel(1024).0);
    #[cfg(feature = "postgres")]
    {
        use sea_orm::sqlx::postgres::{PgListener, PgPoolOptions};
        let options = db.get_postgres_connection_pool().connect_options();
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy_with((*options).clone());
        let weak = Arc::downgrade(&sender);
        tokio::spawn(async move {
            while weak.strong_count() > 0 {
                let result = async {
                    let mut listener = PgListener::connect_with(&pool).await?;
                    listener.listen("mumu_task_changed").await?;
                    loop {
                        let Ok(event) = tokio::time::timeout(
                            std::time::Duration::from_secs(30),
                            listener.recv(),
                        )
                        .await
                        else {
                            if weak.strong_count() == 0 {
                                break;
                            }
                            continue;
                        };
                        let event = event?;
                        let Some(sender) = weak.upgrade() else { break };
                        let _ = sender.send(event.payload().to_owned());
                    }
                    Ok::<_, sea_orm::sqlx::Error>(())
                }
                .await;
                if result.is_err() {
                    tracing::warn!("Task notifications unavailable, using snapshot polling");
                    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                }
            }
        });
    }
    #[cfg(not(feature = "postgres"))]
    let _ = db;
    sender
}

pub struct LiveSnapshot {
    pub task: TaskRecord,
    pub version: i64,
    pub cursor: i64,
    pub events: Vec<Value>,
}

impl SharedTasks {
    pub fn subscribe_changes(&self) -> broadcast::Receiver<String> {
        self.wakeups.subscribe()
    }

    pub async fn publish(&self, id: &str, event: &TaskEvent) -> Result<(), DbErr> {
        const PUBLISH: &str = "WITH next_event AS (
                UPDATE background_tasks SET cursor_id=cursor_id+1
                WHERE task_id=$1 AND owner=$2 AND lease_until>clock_timestamp() RETURNING cursor_id
                ), trimmed AS (
                DELETE FROM background_task_events e USING next_event n
                WHERE e.task_id=$1
                AND e.cursor_id<=n.cursor_id-200
                ), inserted AS (
                INSERT INTO background_task_events(task_id,cursor_id,event)
                SELECT $1,cursor_id,$3 FROM next_event RETURNING task_id
                ) SELECT pg_notify('mumu_task_changed', task_id) FROM inserted";
        let event =
            serde_json::to_value(event).map_err(|_| DbErr::Custom("invalid live output".into()))?;
        // 同一行分配游标，按提交顺序消费。只保留最近 200 个实时分片。
        self.db
            .query_one(sql(
                PUBLISH,
                [id.into(), self.owner.clone().into(), event.into()],
            ))
            .await?;
        Ok(())
    }

    pub async fn snapshot(
        &self,
        id: &str,
        user: &str,
        after: Option<(i64, i64)>,
    ) -> Result<Option<LiveSnapshot>, DbErr> {
        const SNAPSHOT: &str = "SELECT record,version,t.cursor_id,
                (SELECT jsonb_agg(event ORDER BY e.cursor_id) FROM background_task_events e
                WHERE e.task_id=t.task_id AND $4::bigint>=0 AND e.cursor_id>$4
                AND e.created_at>clock_timestamp()-interval '60 seconds') AS events
                FROM background_tasks t
                WHERE task_id=$1 AND user_id=$2
                AND (version<>$3 OR t.cursor_id<>$4)
                UNION ALL SELECT NULL::jsonb,NULL::bigint,NULL::bigint,NULL::jsonb WHERE $3>0
                AND NOT EXISTS (SELECT 1 FROM background_tasks WHERE task_id=$1 AND user_id=$2)";
        let (version, cursor) = after.unwrap_or((0, -1));
        // 首包只读快照。后续在同一 MVCC 快照中读取新分片与终态，避免漏掉末尾输出。
        let row = self
            .db
            .query_one(sql(
                SNAPSHOT,
                [id.into(), user.into(), version.into(), cursor.into()],
            ))
            .await?;
        row.map(|row| {
            if row.try_get::<Option<i64>>("", "version")?.is_none() {
                return Err(DbErr::RecordNotFound("subscription ended".into()));
            }
            let events = match row.try_get::<Option<Value>>("", "events")? {
                Some(Value::Array(values)) => values,
                _ => Vec::new(),
            };
            Ok(LiveSnapshot {
                task: decode(&row)?,
                version: row.try_get("", "version")?,
                cursor: row.try_get("", "cursor_id")?,
                events,
            })
        })
        .transpose()
    }
}
