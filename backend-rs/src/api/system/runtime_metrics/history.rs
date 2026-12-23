//! 定时写入每实例最近一小时的聚合采样。磁盘不可用时保留内存历史并通知管理员。
use super::{sample, DatabaseConnection, TaskRegistry, Value};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        LazyLock,
    },
};
use tokio::{fs, sync::RwLock};

const KEEP: usize = 720;
static HISTORY: LazyLock<RwLock<VecDeque<Point>>> = LazyLock::new(Default::default);
static FAILED: AtomicBool = AtomicBool::new(false);

#[derive(Default, Clone, Serialize, Deserialize)]
struct Counters {
    server_errors: u64,
    rejections: u64,
    model_errors: u64,
    legacy: u64,
    conflicts: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
enum Alert {
    #[serde(rename = "数据库连接预算超配")]
    OverBudget,
    #[serde(rename = "数据库锁等待超过一秒")]
    LockWait,
    #[serde(rename = "HTTP 5xx")]
    ServerError,
    #[serde(rename = "容量拒绝")]
    Capacity,
    #[serde(rename = "模型调用或配额服务异常")]
    Model,
    #[serde(rename = "旧客户端未携带正文版本")]
    Legacy,
    #[serde(rename = "数据库或任务指标不可用")]
    Unavailable,
}

#[derive(Clone, Serialize, Deserialize)]
struct Point {
    at: chrono::DateTime<chrono::Utc>,
    tasks: Option<u64>,
    batches: Option<u64>,
    model: u64,
    waiting: u64,
    pool_active: Option<u64>,
    pool_total: Option<u64>,
    lock_waiters: Option<u64>,
    oldest_wait_ms: Option<u64>,
    errors: u64,
    rejected: u64,
    conflicts: u64,
    alerts: Vec<Alert>,
}

fn point(data: &Value, previous: &mut Counters) -> Point {
    let n = |v: &Value| v.as_u64().unwrap_or(0);
    let now = Counters {
        server_errors: n(&data["http"]["errors_5xx"]),
        rejections: n(&data["tasks"]["rejected"])
            + n(&data["batches"]["rejected"])
            + n(&data["model"]["rejected"]),
        model_errors: n(&data["model"]["errors"]) + n(&data["model"]["unavailable"]),
        legacy: n(&data["chapter_writes"]["unversioned_content_attempts"]),
        conflicts: n(&data["chapter_writes"]["conflicts"]),
    };
    let mut p = Point {
        at: chrono::Utc::now(),
        tasks: data["tasks"]["active"].as_u64(),
        batches: data["batches"]["active"].as_u64(),
        model: n(&data["model"]["in_flight"]),
        waiting: n(&data["model"]["waiting"]),
        pool_active: data["database_pool"]["active"].as_u64(),
        pool_total: data["database_pool"]["total"].as_u64(),
        lock_waiters: data["database"]["lock_waiters"].as_u64(),
        oldest_wait_ms: data["database"]["oldest_wait_ms"].as_u64(),
        errors: now.server_errors.saturating_sub(previous.server_errors),
        rejected: now.rejections.saturating_sub(previous.rejections),
        conflicts: now.conflicts.saturating_sub(previous.conflicts),
        alerts: vec![],
    };
    for (trigger, label) in [
        (
            data["database"]["budget"]["headroom"]
                .as_i64()
                .is_some_and(|n| n < 0),
            Alert::OverBudget,
        ),
        (
            p.oldest_wait_ms.is_some_and(|ms| ms > 1000),
            Alert::LockWait,
        ),
        (p.errors > 0, Alert::ServerError),
        (p.rejected > 0, Alert::Capacity),
        (now.model_errors > previous.model_errors, Alert::Model),
        (now.legacy > previous.legacy, Alert::Legacy),
        (
            p.tasks.is_none()
                || p.batches.is_none()
                || p.pool_total.is_none()
                || data["database"]["unavailable"] == true,
            Alert::Unavailable,
        ),
    ] {
        if trigger {
            p.alerts.push(label);
        }
    }
    *previous = now;
    p
}

fn retain_recent(history: &mut VecDeque<Point>, now: chrono::DateTime<chrono::Utc>) {
    let cutoff = now - chrono::Duration::hours(1);
    history.retain(|p| p.at > cutoff && p.at <= now);
    if history.len() > KEEP {
        history.drain(..history.len() - KEEP);
    }
}

pub async fn recent() -> Value {
    let history = HISTORY.read().await;
    let last_alert = history.iter().rev().find(|p| !p.alerts.is_empty());
    serde_json::json!({"storage_error":FAILED.load(Ordering::Relaxed),
        "latest_alert":last_alert, "points":history.iter().rev().take(60).collect::<Vec<_>>()})
}

async fn save(path: &std::path::Path, bytes: Vec<u8>) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).await?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).await?;
    fs::rename(tmp, path).await
}

pub fn start(db: Option<DatabaseConnection>, registry: TaskRegistry, port: u16) {
    tokio::spawn(async move {
        let path = PathBuf::from(format!("data/runtime/metrics-{port}.json"));
        let mut previous = Counters::default();
        match fs::read(&path).await {
            Ok(raw) => match serde_json::from_slice::<VecDeque<Point>>(&raw) {
                Ok(mut history) => {
                    retain_recent(&mut history, chrono::Utc::now());
                    *HISTORY.write().await = history;
                }
                Err(_) => tracing::warn!("Invalid runtime metrics history"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => tracing::warn!("Could not load runtime metrics history"),
        }
        loop {
            let data = sample(&registry, db.as_ref()).await;
            let p = point(&data, &mut previous);
            if !p.alerts.is_empty() {
                tracing::warn!(alerts=?p.alerts, "Runtime alert");
            }
            let bytes = {
                let mut history = HISTORY.write().await;
                let now = p.at;
                history.push_back(p);
                retain_recent(&mut history, now);
                serde_json::to_vec(&*history)
            };
            let failed = match bytes {
                Ok(bytes) => save(&path, bytes).await.is_err(),
                Err(_) => true,
            };
            if !FAILED.swap(failed, Ordering::Relaxed) && failed {
                tracing::warn!("Runtime metrics persistence failed");
            }
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_expires_old_points_and_bounds_reloaded_samples() {
        let p = point(&Value::Null, &mut Counters::default());
        let mut history = VecDeque::from(vec![p.clone(); KEEP + 5]);
        retain_recent(&mut history, p.at);
        assert_eq!(history.len(), KEEP);
        retain_recent(&mut history, p.at + chrono::Duration::hours(1));
        assert!(history.is_empty());
        let mut data = serde_json::to_value(&p).unwrap();
        data["alerts"] = serde_json::json!(["unknown"]);
        assert!(serde_json::from_value::<Point>(data).is_err());
    }

    #[test]
    fn alerts_show_overcommit_and_live_lock_waits() {
        let data = serde_json::json!({"tasks":{"active":0},"batches":{"active":0},
            "database_pool":{"total":1},"database":{"budget":{"headroom":-1},
            "oldest_wait_ms":1100,"lock_waiters":1}});
        let sample = point(&data, &mut Counters::default());
        assert!(matches!(
            sample.alerts.as_slice(),
            [Alert::OverBudget, Alert::LockWait]
        ));
        assert_eq!(sample.lock_waiters, Some(1));
    }

    #[test]
    fn alerts_only_repeat_on_new_events() {
        let data = serde_json::json!({"tasks":{"active":0,"rejected":2},"batches":{"active":0},
            "http":{"errors_5xx":1},"database_pool":{"total":2}});
        let mut last = Counters::default();
        let p = point(&data, &mut last);
        assert_eq!((p.errors, p.rejected, p.alerts.len()), (1, 2, 2));
        assert!(point(&data, &mut last).alerts.is_empty());
        assert!(!point(&Value::Null, &mut last).alerts.is_empty());
    }
}
