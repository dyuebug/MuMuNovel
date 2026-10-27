use sea_orm::{ConnectOptions, Database, DatabaseConnection};
use tracing::info;

use crate::config::AppConfig;

fn database_driver_label(url: &str) -> &'static str {
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        "postgres"
    } else if url.starts_with("sqlite:") {
        "sqlite"
    } else {
        "unknown"
    }
}

pub async fn connect(
    cfg: &AppConfig,
) -> Result<DatabaseConnection, Box<dyn std::error::Error + Send + Sync>> {
    let driver = database_driver_label(&cfg.database_url);
    // 精简构建仍可读取同一配置；在连接前给出缺失驱动的明确诊断。
    if (driver == "postgres" && !cfg!(feature = "postgres"))
        || (driver == "sqlite" && !cfg!(feature = "sqlite"))
    {
        return Err(format!("Database driver {driver} is not enabled in this build").into());
    }
    let mut opt = ConnectOptions::new(cfg.database_url.clone());
    opt.sqlx_logging(false)
        .max_connections(cfg.database_pool_size)
        .sqlx_logging_level(log::LevelFilter::Info);

    info!(
        "Connecting to database (driver={}, mode={})...",
        database_driver_label(&cfg.database_url),
        cfg.runtime_mode.as_str()
    );

    let db = Database::connect(opt).await?;
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppRuntimeMode;

    fn config(database_url: &str) -> AppConfig {
        AppConfig {
            app_host: "127.0.0.1".into(),
            app_port: 0,
            app_name: "feature-test".into(),
            app_version: "test".into(),
            database_url: database_url.into(),
            database_pool_size: 1,
            enable_startup_schema_sync: false,
            log_level: "error".into(),
            debug: true,
            runtime_mode: AppRuntimeMode::Development,
            cors_origins: String::new(),
            jwt_secret: "test-only".into(),
            static_dir: String::new(),
            local_auth_enabled: false,
            local_auth_username: String::new(),
            local_auth_password: String::new(),
            local_auth_display_name: String::new(),
            linuxdo_client_id: String::new(),
            linuxdo_client_secret: String::new(),
            linuxdo_redirect_uri: String::new(),
            frontend_url: String::new(),
            session_expire_minutes: 120,
            session_refresh_threshold_minutes: 30,
            chapter_candidate_rust_executor_enabled: true,
            chapter_candidate_rust_executor_fallback_on_error: false,
            chapter_candidate_rust_executor_disabled_reason: String::new(),
            chapter_candidate_rust_executor_rollback_boundary: String::new(),
            rust_migration_noop_executor_smoke_enabled: false,
        }
    }

    #[test]
    fn feature_driver_labels_cover_both_postgres_schemes_and_sqlite() {
        assert_eq!(database_driver_label("postgres://fixture"), "postgres");
        assert_eq!(database_driver_label("postgresql://fixture"), "postgres");
        assert_eq!(database_driver_label("sqlite::memory:"), "sqlite");
        assert_eq!(database_driver_label("mysql://fixture"), "unknown");
    }

    #[cfg(feature = "sqlite")]
    #[tokio::test]
    async fn feature_sqlite_connects_and_executes_query() {
        use sea_orm::{ConnectionTrait, DatabaseBackend, Statement};
        let db = connect(&config("sqlite::memory:"))
            .await
            .expect("SQLite connection");
        let row = db
            .query_one(Statement::from_string(
                DatabaseBackend::Sqlite,
                "SELECT 1 AS value",
            ))
            .await
            .expect("query")
            .expect("row");
        assert_eq!(row.try_get::<i32>("", "value").unwrap(), 1);
        db.close().await.expect("close SQLite");
    }

    #[cfg(not(feature = "postgres"))]
    #[tokio::test]
    async fn feature_disabled_postgres_is_rejected_before_network_access() {
        for url in [
            "postgres://127.0.0.1:1/unused",
            "postgresql://127.0.0.1:1/unused",
        ] {
            let error = connect(&config(url))
                .await
                .expect_err("PostgreSQL disabled");
            assert_eq!(
                error.to_string(),
                "Database driver postgres is not enabled in this build"
            );
        }
    }

    #[cfg(not(feature = "sqlite"))]
    #[tokio::test]
    async fn feature_disabled_sqlite_is_rejected_explicitly() {
        let error = connect(&config("sqlite::memory:"))
            .await
            .expect_err("SQLite disabled");
        assert_eq!(
            error.to_string(),
            "Database driver sqlite is not enabled in this build"
        );
    }
}
