//! 准入事务的锁命名空间固定，滚动升级期间新旧实例仍须互斥。
use sea_orm::{
    ConnectionTrait, DatabaseBackend, DatabaseConnection, DatabaseTransaction, DbErr, Statement,
};
#[cfg(any(test, feature = "postgres"))]
use serde_json::json;
use serde_json::Value;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub enum Admission {
    Task = 1,
    Chapter = 2,
}

#[derive(Default)]
struct Timing {
    calls: AtomicU64,
    total_us: AtomicU64,
    max_us: AtomicU64,
}

#[cfg(feature = "postgres")]
impl Timing {
    fn snapshot(&self) -> Value {
        json!({"calls": self.calls.load(Relaxed), "total_us": self.total_us.load(Relaxed),
            "max_us": self.max_us.load(Relaxed)})
    }
}

static TASK: std::sync::LazyLock<Timing> = std::sync::LazyLock::new(Timing::default);
static CHAPTER: std::sync::LazyLock<Timing> = std::sync::LazyLock::new(Timing::default);

impl Admission {
    pub async fn lock(self, tx: &DatabaseTransaction) -> Result<(), DbErr> {
        if tx.get_database_backend() != DatabaseBackend::Postgres {
            // SQLite 的前置写入已取得写锁。
            return Ok(());
        }
        let timing = match self {
            Self::Task => &TASK,
            Self::Chapter => &CHAPTER,
        };
        let start = std::time::Instant::now();
        tx.query_one(Statement::from_sql_and_values(
            DatabaseBackend::Postgres,
            "SELECT pg_advisory_xact_lock(1297435989, $1::int)",
            [(self as i32).into()],
        ))
        .await?;
        let us = start.elapsed().as_micros() as u64;
        timing.total_us.fetch_add(us, Relaxed);
        timing.max_us.fetch_max(us, Relaxed);
        timing.calls.fetch_add(1, Relaxed);
        Ok(())
    }
}

#[cfg(any(test, feature = "postgres"))]
fn budget(pool: u32, instances: usize, shared_model: Option<usize>, available: i64) -> Value {
    let listener = i64::from(shared_model.is_some());
    let model = shared_model.unwrap_or_default() as i64;
    let per_instance = i64::from(pool) + model + listener;
    let planned = per_instance * instances as i64;
    json!({"instances":instances,"business":pool,"model":model,"listener":listener,
        "per_instance":per_instance,"planned":planned,"available":available,
        "headroom":available-planned})
}

/// 仅导出计数，不读取查询文本。连接槽按服务器计算，等待者仅统计当前数据库。
pub async fn diagnostics(db: &DatabaseConnection, shared: bool) -> Result<Option<Value>, DbErr> {
    #[cfg(feature = "postgres")]
    if let DatabaseConnection::SqlxPostgresPoolConnection(_) = db {
        let row = db.query_one(Statement::from_string(DatabaseBackend::Postgres,
            "SELECT current_setting('max_connections')::bigint
                - current_setting('superuser_reserved_connections')::bigint
                - COALESCE(current_setting('reserved_connections',true)::bigint,0) AS available,
             (SELECT count(*) FROM pg_stat_activity WHERE backend_type='client backend') AS sessions,
             count(DISTINCT l.pid) AS waiters,
             COALESCE(EXTRACT(EPOCH FROM (clock_timestamp()-min(l.waitstart))) * 1000,0)::bigint AS wait_ms
             FROM pg_locks l JOIN pg_stat_activity a ON a.pid=l.pid
             WHERE NOT l.granted AND a.datname=current_database()"))
            .await?.ok_or_else(|| DbErr::Custom("database metrics unavailable".into()))?;
        let limits = crate::tasks::capacity::limits();
        let pool = db
            .get_postgres_connection_pool()
            .options()
            .get_max_connections();
        let available = row.try_get::<i64>("", "available")?;
        return Ok(Some(json!({
            "budget":budget(pool,limits.instances,shared.then_some(limits.model),available),
            "sessions":row.try_get::<i64>("","sessions")?,
            "lock_waiters":row.try_get::<i64>("","waiters")?,
            "oldest_wait_ms":row.try_get::<i64>("","wait_ms")?,
            "admission":{"task":TASK.snapshot(),"chapter":CHAPTER.snapshot()}
        })));
    }
    #[cfg(not(feature = "postgres"))]
    let _ = (db, shared);
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accounts_for_replicas_listener_and_quota_without_underflow() {
        let shared = budget(50, 2, Some(24), 97);
        assert_eq!(shared["planned"], 150);
        assert_eq!(shared["headroom"], -53);
        let local = budget(50, 1, None, 97);
        assert_eq!(local["headroom"], 47);
        assert_eq!(local["listener"], 0);
        assert_eq!(budget(20, 2, Some(24), 97)["headroom"], 7);
    }
}
