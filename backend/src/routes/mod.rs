mod assignments;
pub mod auth;
mod health;
mod my_assignments;
mod reports;
mod respondents;
pub mod surveys;

use axum::{
    Router,
    http::{HeaderMap, HeaderValue},
    middleware,
    routing::{get, post, put},
};

use crate::auth::origin::check_origin;
use crate::error::ApiError;
use crate::state::AppState;

/// Tamaño de página por defecto y máximo duro para todos los listados.
pub(crate) const DEFAULT_PAGE_SIZE: i64 = 50;
pub(crate) const MAX_PAGE_SIZE: i64 = 200;

/// Valida `limit`/`offset` de la query y devuelve valores seguros para SQL.
pub(crate) fn resolve_page(
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<(i64, i64), ApiError> {
    let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE);
    if !(1..=MAX_PAGE_SIZE).contains(&limit) {
        return Err(ApiError::BadRequest(format!(
            "limit debe estar entre 1 y {MAX_PAGE_SIZE}"
        )));
    }
    let offset = offset.unwrap_or(0);
    if offset < 0 {
        return Err(ApiError::BadRequest(
            "offset no puede ser negativo".to_string(),
        ));
    }
    Ok((limit, offset))
}

/// El total va en cabecera para no romper la forma de lista del JSON.
pub(crate) fn page_headers(total: i64) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert("x-total-count", HeaderValue::from(total));
    headers
}

/// Referencia mínima a una persona; nunca incluye hash ni datos sensibles.
#[derive(serde::Serialize)]
pub(crate) struct PersonRef {
    pub(crate) id: i64,
    pub(crate) username: String,
    pub(crate) display_name: String,
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(health::health))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/change-password", post(auth::change_password))
        .route("/api/surveys", get(surveys::list).post(surveys::create))
        .route(
            "/api/surveys/{id}",
            get(surveys::detail).put(surveys::update),
        )
        .route("/api/surveys/{id}/publish", post(surveys::publish))
        .route("/api/surveys/{id}/close", post(surveys::close))
        .route("/api/surveys/{id}/results", get(reports::results))
        .route("/api/surveys/{id}/report.xlsx", get(reports::download))
        .route(
            "/api/surveys/{id}/assignments",
            post(assignments::create_for_survey),
        )
        .route("/api/assignments", get(assignments::list))
        .route("/api/assignments/{id}", get(assignments::detail))
        .route("/api/my/assignments", get(my_assignments::list))
        .route("/api/my/assignments/{id}", get(my_assignments::detail))
        .route(
            "/api/my/assignments/{id}/answers/{question_id}",
            put(my_assignments::save_answer),
        )
        .route(
            "/api/my/assignments/{id}/submit",
            post(my_assignments::submit),
        )
        .route(
            "/api/respondents",
            get(respondents::list).post(respondents::create),
        )
        .with_state(state)
        .fallback(crate::static_assets::serve)
        .layer(middleware::from_fn(check_origin))
}
