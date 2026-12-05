use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use sqlx::{ConnectOptions, SqlitePool};

pub async fn connect(path: &Path) -> anyhow::Result<SqlitePool> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .foreign_keys(true)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5))
        .log_statements(tracing::log::LevelFilter::Debug);

    SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await
        .with_context(|| format!("no se pudo abrir la base de datos {}", path.display()))
}

pub async fn migrate(pool: &SqlitePool) -> anyhow::Result<()> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .context("falló la aplicación de migraciones")
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn memory_pool() -> SqlitePool {
        let options = SqliteConnectOptions::new()
            .filename(":memory:")
            .foreign_keys(true);
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn migrations_create_catalog_and_enable_foreign_keys() {
        let pool = memory_pool().await;
        migrate(&pool).await.unwrap();

        let roles: i64 = sqlx::query_scalar("SELECT count(*) FROM roles")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(roles, 3);

        let foreign_keys: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(foreign_keys, 1);
    }

    #[tokio::test]
    async fn published_versions_are_immutable() {
        let pool = memory_pool().await;
        migrate(&pool).await.unwrap();

        sqlx::query(
            "INSERT INTO users (id, username, display_name, password_hash)
             VALUES (1, 'admin', 'Admin', 'x')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO surveys (id, created_by, title, start_at, end_at)
             VALUES (1, 1, 'Demo', '2026-01-01T00:00:00.000Z', '2026-12-31T00:00:00.000Z')",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO survey_versions (id, survey_id, version_number, status, title, created_by)
             VALUES (1, 1, 1, 'published', 'Demo', 1)",
        )
        .execute(&pool)
        .await
        .unwrap();

        let result = sqlx::query("UPDATE survey_versions SET title = 'cambio' WHERE id = 1")
            .execute(&pool)
            .await;
        assert!(result.is_err());
    }
}
