//! 只保留进程级聚合值，不记录 URL、用户标识或正文。
use crate::api::accounts::shared::{check_admin, UserAdminApiError};
use crate::{
    services::accounts::auth::Claims,
    tasks::{capacity, registry::TaskRegistry},
};
use axum::{extract::Extension, Json};
use sea_orm::DatabaseConnection;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

mod history;
pub use history::start;

static REQUESTS: AtomicU64 = AtomicU64::new(0);
static FAILURES: AtomicU64 = AtomicU64::new(0);
static CLIENT_ERRORS: AtomicU64 = AtomicU64::new(0);
static SSE: AtomicU64 = AtomicU64::new(0);
static LATENCY: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
const BUCKETS: [u64; 7] = [5, 10, 25, 50, 100, 500, 1000];

pub fn http(status: axum::http::StatusCode, elapsed: std::time::Duration) {
    REQUESTS.fetch_add(1, Relaxed);
    if status.is_server_error() {
        FAILURES.fetch_add(1, Relaxed);
    }
    if status.is_client_error() {
        CLIENT_ERRORS.fetch_add(1, Relaxed);
    }
    let index = BUCKETS.partition_point(|&ms| std::time::Duration::from_millis(ms) < elapsed);
    LATENCY[index].fetch_add(1, Relaxed);
}

pub struct Subscription;
impl Subscription {
    pub fn open() -> Self {
        SSE.fetch_add(1, Relaxed);
        Self
    }
}
impl Drop for Subscription {
    fn drop(&mut self) {
        SSE.fetch_sub(1, Relaxed);
    }
}

pub fn pool_stats(db: &DatabaseConnection) -> Option<Value> {
    let (total, idle) = match db {
        #[cfg(feature = "postgres")]
        DatabaseConnection::SqlxPostgresPoolConnection(_) => {
            let pool = db.get_postgres_connection_pool();
            (pool.size() as usize, pool.num_idle())
        }
        #[cfg(feature = "sqlite")]
        DatabaseConnection::SqlxSqlitePoolConnection(_) => {
            let pool = db.get_sqlite_connection_pool();
            (pool.size() as usize, pool.num_idle())
        }
        _ => return None,
    };
    let idle = idle.min(total);
    Some(json!({"active":total-idle,"idle":idle,"total":total}))
}

pub async fn runtime(
    Extension(claims): Extension<Claims>,
    Extension(registry): Extension<TaskRegistry>,
    db: Option<Extension<DatabaseConnection>>,
) -> Result<Json<Value>, UserAdminApiError> {
    check_admin(&claims)?;
    let mut data = sample(&registry, db.as_ref().map(|Extension(db)| db)).await;
    data["history"] = history::recent().await;
    Ok(Json(data))
}

async fn sample(registry: &TaskRegistry, db: Option<&DatabaseConnection>) -> Value {
    let database = match db {
        Some(db) => crate::db::runtime::diagnostics(db, registry.shared.is_some())
            .await
            .unwrap_or_else(|_| Some(json!({"unavailable":true}))),
        None => None,
    };
    let batches = match db {
        Some(db) => crate::tasks::batch_capacity::active_count(db).await.ok(),
        None => None,
    };
    let (scope, active) = match &registry.shared {
        Some(store) => ("postgres", store.active_count().await.ok()),
        None => ("local", Some(registry.active_task_ids().await.len() as i64)),
    };
    json!({
        "scope":"process",
        "http":{"requests":REQUESTS.load(Relaxed),"errors_5xx":FAILURES.load(Relaxed),
            "errors_4xx":CLIENT_ERRORS.load(Relaxed),"response_headers_ms_bounds":BUCKETS,
            "bucket_counts":LATENCY.each_ref().map(|n|n.load(Relaxed))},
        "database":database,
        "database_pool":db.and_then(pool_stats),
        "batches":{"active":batches, "rejected":crate::tasks::batch_capacity::rejections()},
        "tasks":{"active":active,"store":scope,"rejected":capacity::rejections(),
            "sse_subscriptions":SSE.load(Relaxed),"limits":capacity::limits()},
        "model":crate::ai::capacity::snapshot(),
        "chapter_writes":crate::services::chapters::crud::write_stats()
    })
}
