use serde_json::Value;
use sqlx::SqlitePool;

/// Registra auditoría sin interrumpir la operación principal si falla.
pub async fn record(
    pool: &SqlitePool,
    actor_user_id: Option<i64>,
    action: &str,
    entity_type: &str,
    entity_id: Option<i64>,
    detail: Value,
) {
    if let Err(error) = sqlx::query(
        "INSERT INTO audit_logs (actor_user_id, action, entity_type, entity_id, detail_json)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(actor_user_id)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(detail.to_string())
    .execute(pool)
    .await
    {
        tracing::error!(%error, action, "no se pudo escribir la auditoría");
    }
}
