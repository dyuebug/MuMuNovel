//! 每个在途调用持有两个事务级锁。取消时 SQLx 回滚，进程退出后由 PostgreSQL 释放。
use super::{limits, AIRequestError};
use sea_orm::sqlx::{
    self,
    postgres::{PgPool, PgPoolOptions},
    Postgres, Transaction,
};
use std::{sync::OnceLock, time::Duration};

static POOL: OnceLock<PgPool> = OnceLock::new();

pub fn configure(db: &sea_orm::DatabaseConnection) {
    let options = db.get_postgres_connection_pool().connect_options();
    let pool = PgPoolOptions::new()
        .max_connections(limits().model as u32)
        .idle_timeout(Duration::from_secs(60))
        .connect_lazy_with((*options).clone());
    POOL.set(pool).expect("duplicate shared model pool");
}

pub fn enabled() -> bool {
    POOL.get().is_some()
}

pub struct Permit(Transaction<'static, Postgres>);

async fn take(
    tx: &mut Transaction<'_, Postgres>,
    class: i32,
    count: usize,
) -> Result<bool, sqlx::Error> {
    // LIMIT 限制命中数，第一把可用锁取得后立即停止扫描。
    sqlx::query_scalar::<_, i32>(
        "SELECT slot FROM generate_series(1, $2::int) AS slot
         WHERE pg_try_advisory_xact_lock($1::int, slot) LIMIT 1",
    )
    .bind(class)
    .bind(count as i32)
    .fetch_optional(&mut **tx)
    .await
    .map(|slot| slot.is_some())
}

async fn attempt(pool: &PgPool, provider: i32) -> Result<Option<Permit>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    if take(&mut tx, 1297436001 + provider, limits().provider).await?
        && take(&mut tx, 1297436000, limits().model).await?
    {
        return Ok(Some(Permit(tx)));
    }
    tx.rollback().await?;
    Ok(None)
}

pub async fn acquire(provider: i32) -> Result<Option<Permit>, AIRequestError> {
    let Some(pool) = POOL.get() else {
        return Ok(None);
    };
    loop {
        match attempt(pool, provider).await {
            Ok(Some(permit)) => return Ok(Some(permit)),
            Ok(None) => tokio::time::sleep(Duration::from_millis(50)).await,
            Err(_) => return Err(super::unavailable()),
        }
    }
}

impl Permit {
    pub async fn lost(&mut self) -> AIRequestError {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            if !matches!(
                tokio::time::timeout(
                    Duration::from_secs(3),
                    sqlx::query("SELECT 1").execute(&mut *self.0)
                )
                .await,
                Ok(Ok(_))
            ) {
                return super::unavailable();
            }
        }
    }
}
