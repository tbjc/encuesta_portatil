use std::sync::Arc;

use sqlx::SqlitePool;

use crate::auth::limiter::LoginLimiter;

#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub limiter: Arc<LoginLimiter>,
}
