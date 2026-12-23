//! 批次记录包含单章后台生成。写入后、提交前校验，拒绝时任务和快照一并回滚。
use super::capacity::{limits, Limits};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, Statement};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static REJECTED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
pub enum AdmissionError {
    Full(&'static str),
    Storage(String),
}

impl From<String> for AdmissionError {
    fn from(error: String) -> Self {
        Self::Storage(error)
    }
}
impl From<&str> for AdmissionError {
    fn from(error: &str) -> Self {
        Self::Storage(error.to_owned())
    }
}
impl From<DbErr> for AdmissionError {
    fn from(error: DbErr) -> Self {
        Self::Storage(error.to_string())
    }
}
impl AdmissionError {
    pub fn map<T>(
        self,
        full: impl FnOnce(&'static str) -> T,
        storage: impl FnOnce(String) -> T,
    ) -> T {
        match self {
            Self::Full(scope) => full(scope),
            Self::Storage(reason) => storage(reason),
        }
    }
}

pub fn rejections() -> u64 {
    REJECTED.load(Relaxed)
}

pub fn rejected(scope: &'static str) -> serde_json::Value {
    serde_json::json!({"success": false, "scope": scope, "code": "batch_capacity_exceeded",
        "message": "章节生成任务已达上限，请等待其他章节生成完成后重试。"})
}

pub async fn active_count(db: &DatabaseConnection) -> Result<i64, DbErr> {
    db.query_one(Statement::from_string(db.get_database_backend(),
        "SELECT COUNT(*) AS count FROM batch_generation_tasks WHERE status IN ('pending','running')"))
        .await?.ok_or_else(|| DbErr::Custom("batch count unavailable".into()))?.try_get("", "count")
}

pub async fn check(tx: &DatabaseTransaction, id: &str) -> Result<(), AdmissionError> {
    check_with(tx, id, limits()).await
}

async fn check_with(tx: &DatabaseTransaction, id: &str, l: &Limits) -> Result<(), AdmissionError> {
    let backend = tx.get_database_backend();
    crate::db::runtime::Admission::Chapter.lock(tx).await?;
    let row = tx.query_one(Statement::from_sql_and_values(backend,
        "SELECT COUNT(*) AS total,
          COUNT(CASE WHEN b.user_id = own.user_id THEN 1 END) AS personal,
          COUNT(CASE WHEN b.user_id = own.user_id AND b.project_id = own.project_id THEN 1 END) AS project
         FROM batch_generation_tasks b JOIN batch_generation_tasks own ON own.id = $1
         WHERE b.status IN ('pending', 'running')", [id.into()]))
        .await?.ok_or("batch usage unavailable")?;
    for (scope, field, limit) in [
        ("global", "total", l.batch_global),
        ("user", "personal", l.batch_user),
        ("project", "project", l.batch_project),
    ] {
        if row.try_get::<i64>("", field)? > limit as i64 {
            REJECTED.fetch_add(1, Relaxed);
            return Err(AdmissionError::Full(scope));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sea_orm::{Database, TransactionTrait};

    async fn setup(url: &str) -> DatabaseConnection {
        let db = Database::connect(url).await.unwrap();
        db.execute_unprepared("CREATE TABLE batch_generation_tasks (
            id TEXT PRIMARY KEY, user_id TEXT NOT NULL, project_id TEXT NOT NULL, status TEXT NOT NULL
        )").await.unwrap();
        db
    }

    async fn submit(
        db: &DatabaseConnection,
        id: &str,
        limits: &Limits,
    ) -> Result<(), AdmissionError> {
        let tx = db.begin().await?;
        tx.execute(Statement::from_sql_and_values(
            tx.get_database_backend(),
            "INSERT INTO batch_generation_tasks VALUES ($1, 'writer', 'book', 'pending')",
            [id.into()],
        ))
        .await?;
        check_with(&tx, id, limits).await?;
        tx.commit().await?;
        Ok(())
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn admission_and_resume_roll_back_until_a_slot_is_free() {
        let db = setup("sqlite::memory:").await;
        let mut limits = Limits::default();
        submit(&db, "one", &limits).await.unwrap();
        for (scope, global, user, project) in
            [("project", 3, 2, 1), ("user", 3, 1, 2), ("global", 1, 2, 3)]
        {
            limits.batch_global = global;
            limits.batch_user = user;
            limits.batch_project = project;
            assert_eq!(
                submit(&db, "two", &limits).await,
                Err(AdmissionError::Full(scope))
            );
            assert_eq!(active_count(&db).await.unwrap(), 1);
        }
        db.execute_unprepared(
            "INSERT INTO batch_generation_tasks VALUES
            ('two','writer','book','failed')",
        )
        .await
        .unwrap();
        let tx = db.begin().await.unwrap();
        tx.execute_unprepared("UPDATE batch_generation_tasks SET status='running' WHERE id='two'")
            .await
            .unwrap();
        assert_eq!(
            check_with(&tx, "two", &limits).await,
            Err(AdmissionError::Full("global"))
        );
        tx.rollback().await.unwrap();
        db.execute_unprepared(
            "UPDATE batch_generation_tasks SET status='cancelled' WHERE id='one'",
        )
        .await
        .unwrap();
        assert_eq!(active_count(&db).await.unwrap(), 0);
        submit(&db, "three", &limits).await.unwrap();
    }

    #[cfg(feature = "postgres")]
    #[tokio::test]
    #[ignore = "requires an empty disposable PostgreSQL database"]
    async fn postgres_last_batch_slot_is_exclusive() {
        let url =
            std::env::var("MUMU_SHARED_TASK_TEST_DATABASE_URL").expect("disposable database URL");
        let db = setup(&url).await;
        let peer = Database::connect(&url).await.unwrap();
        let limits = Limits {
            batch_global: 1,
            ..Limits::default()
        };
        let (a, b) = tokio::join!(submit(&db, "a", &limits), submit(&peer, "b", &limits));
        assert!(matches!(
            (a, b),
            (Ok(()), Err(AdmissionError::Full("global")))
                | (Err(AdmissionError::Full("global")), Ok(()))
        ));
        assert_eq!(active_count(&db).await.unwrap(), 1);
    }
}
