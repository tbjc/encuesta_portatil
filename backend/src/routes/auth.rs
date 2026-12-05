use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::audit;
use crate::auth::{self, AuthUser, password};
use crate::error::ApiError;
use crate::state::AppState;

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    user: AuthUser,
    expires_at: String,
}

#[derive(Deserialize)]
pub struct ChangePasswordRequest {
    current_password: String,
    new_password: String,
}

pub async fn login(
    State(state): State<AppState>,
    ConnectInfo(address): ConnectInfo<SocketAddr>,
    Json(body): Json<LoginRequest>,
) -> Result<Response, ApiError> {
    let username = auth::validate_username(&body.username)?;
    if body.password.is_empty() || body.password.chars().count() > 256 {
        return Err(ApiError::InvalidCredentials);
    }

    let keys = [
        format!("ip:{}", address.ip()),
        format!("user:{}", username.to_lowercase()),
    ];
    if !state.limiter.allow(&keys) {
        return Err(ApiError::TooManyRequests);
    }

    let row = sqlx::query_as::<_, (i64, String, String, String)>(
        "SELECT id, username, display_name, password_hash
         FROM users
         WHERE username = ? AND is_active = 1",
    )
    .bind(username)
    .fetch_optional(&state.pool)
    .await?;

    let Some((user_id, stored_username, _display_name, password_hash)) = row else {
        let _ = password::verify_password(&body.password, auth::dummy_hash());
        record_failure(&state, &keys, username, address).await;
        return Err(ApiError::InvalidCredentials);
    };

    if !password::verify_password(&body.password, &password_hash) {
        record_failure(&state, &keys, username, address).await;
        return Err(ApiError::InvalidCredentials);
    }
    state.limiter.clear(&keys);

    let token = auth::generate_token();
    let expires_at = auth::timestamp(auth::session_expiry());
    sqlx::query("INSERT INTO user_sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)")
        .bind(auth::hash_token(&token))
        .bind(user_id)
        .bind(&expires_at)
        .execute(&state.pool)
        .await?;

    let user = auth::load_session_user(&state.pool, &token)
        .await?
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("la sesión recién creada no existe")))?;

    audit::record(
        &state.pool,
        Some(user_id),
        "auth.login_success",
        "user",
        Some(user_id),
        json!({ "username": stored_username, "ip": address.ip().to_string() }),
    )
    .await;

    let cookie = HeaderValue::from_str(&auth::session_cookie(&token))
        .map_err(|error| ApiError::Internal(error.into()))?;
    let mut response = Json(LoginResponse { user, expires_at }).into_response();
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(response)
}

pub async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    if let Some(token) = auth::session_token(&headers) {
        sqlx::query(
            "UPDATE user_sessions SET revoked_at = ?
             WHERE token_hash = ? AND revoked_at IS NULL",
        )
        .bind(auth::now_timestamp())
        .bind(auth::hash_token(token))
        .execute(&state.pool)
        .await?;
    }

    let cookie = HeaderValue::from_str(&auth::expired_session_cookie())
        .map_err(|error| ApiError::Internal(error.into()))?;
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(response)
}

pub async fn me(user: AuthUser) -> Json<AuthUser> {
    Json(user)
}

pub async fn change_password(
    State(state): State<AppState>,
    user: AuthUser,
    headers: HeaderMap,
    Json(body): Json<ChangePasswordRequest>,
) -> Result<Json<Value>, ApiError> {
    auth::validate_new_password(&body.new_password)?;

    let stored: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = ? AND is_active = 1")
            .bind(user.id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(ApiError::Unauthorized("Sesión inválida o vencida"))?;

    if !password::verify_password(&body.current_password, &stored) {
        return Err(ApiError::InvalidCredentials);
    }

    let new_hash = password::hash_password(&body.new_password)?;
    let now = auth::now_timestamp();

    let mut transaction = state.pool.begin().await?;
    sqlx::query(
        "UPDATE users SET password_hash = ?, must_change_password = 0, updated_at = ? WHERE id = ?",
    )
    .bind(&new_hash)
    .bind(&now)
    .bind(user.id)
    .execute(&mut *transaction)
    .await?;

    if let Some(token) = auth::session_token(&headers) {
        sqlx::query(
            "UPDATE user_sessions SET revoked_at = ?
             WHERE user_id = ? AND token_hash <> ? AND revoked_at IS NULL",
        )
        .bind(&now)
        .bind(user.id)
        .bind(auth::hash_token(token))
        .execute(&mut *transaction)
        .await?;
    }

    sqlx::query(
        "INSERT INTO audit_logs (actor_user_id, action, entity_type, entity_id)
         VALUES (?, 'auth.password_change', 'user', ?)",
    )
    .bind(user.id)
    .bind(user.id)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;
    Ok(Json(json!({ "status": "ok" })))
}

async fn record_failure(state: &AppState, keys: &[String], username: &str, address: SocketAddr) {
    state.limiter.record_failure(keys);
    audit::record(
        &state.pool,
        None,
        "auth.login_failed",
        "user",
        None,
        json!({ "username": username, "ip": address.ip().to_string() }),
    )
    .await;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{Router, body::Body, extract::connect_info::ConnectInfo, http::Request};
    use http_body_util::BodyExt;
    use sqlx::SqlitePool;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use tower::ServiceExt;

    use super::*;
    use crate::auth::limiter::LoginLimiter;
    use crate::db;
    use crate::routes::build_router;
    use crate::state::AppState;

    const PASSWORD: &str = "correct horse battery";

    async fn test_state() -> AppState {
        let options = SqliteConnectOptions::new()
            .filename(":memory:")
            .foreign_keys(true);
        let pool: SqlitePool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        db::migrate(&pool).await.unwrap();

        let hash = password::hash_password(PASSWORD).unwrap();
        sqlx::query(
            "INSERT INTO users (id, username, display_name, password_hash)
             VALUES (1, 'admin', 'Admin', ?)",
        )
        .bind(&hash)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id)
             SELECT 1, id FROM roles WHERE code = 'administrator'",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO users (id, username, display_name, password_hash, must_change_password)
             VALUES (2, 'nuevo', 'Nuevo', ?, 1)",
        )
        .bind(&hash)
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO user_roles (user_id, role_id)
             SELECT 2, id FROM roles WHERE code = 'respondent'",
        )
        .execute(&pool)
        .await
        .unwrap();

        AppState {
            pool,
            limiter: Arc::new(LoginLimiter::default()),
        }
    }

    fn with_connect_info(mut request: Request<Body>) -> Request<Body> {
        request
            .extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40_000))));
        request
    }

    fn login_request(username: &str, password: &str) -> Request<Body> {
        with_connect_info(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "username": username, "password": password }).to_string(),
                ))
                .unwrap(),
        )
    }

    fn authed(method: &str, uri: &str, cookie: &str) -> Request<Body> {
        with_connect_info(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
    }

    fn change_password_request(cookie: &str, current: &str, new: &str) -> Request<Body> {
        with_connect_info(
            Request::builder()
                .method("POST")
                .uri("/api/auth/change-password")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::COOKIE, cookie)
                .body(Body::from(
                    json!({ "current_password": current, "new_password": new }).to_string(),
                ))
                .unwrap(),
        )
    }

    async fn do_login(app: &Router, username: &str, password: &str) -> Response {
        app.clone()
            .oneshot(login_request(username, password))
            .await
            .unwrap()
    }

    fn cookie_of(response: &Response) -> String {
        response
            .headers()
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_string()
    }

    async fn body_json(response: Response) -> Value {
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn login_sets_cookie_and_me_returns_roles() {
        let app = build_router(test_state().await);

        let response = do_login(&app, "admin", PASSWORD).await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = cookie_of(&response);
        assert!(cookie.starts_with("encuestas_session="));

        let body = body_json(response).await;
        assert_eq!(body["user"]["username"], "admin");
        assert_eq!(body["user"]["roles"], json!(["administrator"]));

        let me = app
            .oneshot(authed("GET", "/api/auth/me", &cookie))
            .await
            .unwrap();
        assert_eq!(me.status(), StatusCode::OK);
        let me_body = body_json(me).await;
        assert_eq!(me_body["must_change_password"], false);
    }

    #[tokio::test]
    async fn me_requires_a_session() {
        let app = build_router(test_state().await);
        let response = app
            .oneshot(with_connect_info(
                Request::builder()
                    .method("GET")
                    .uri("/api/auth/me")
                    .header(header::HOST, "127.0.0.1:8080")
                    .body(Body::empty())
                    .unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn wrong_password_is_rejected_without_cookie() {
        let app = build_router(test_state().await);
        let response = do_login(&app, "admin", "contraseña incorrecta").await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(header::SET_COOKIE).is_none());
        let body = body_json(response).await;
        assert_eq!(body["error"], "invalid_credentials");
    }

    #[tokio::test]
    async fn inactive_user_cannot_login() {
        let state = test_state().await;
        sqlx::query("UPDATE users SET is_active = 0 WHERE id = 1")
            .execute(&state.pool)
            .await
            .unwrap();
        let app = build_router(state);
        let response = do_login(&app, "admin", PASSWORD).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn logout_revokes_the_session() {
        let app = build_router(test_state().await);
        let login = do_login(&app, "admin", PASSWORD).await;
        let cookie = cookie_of(&login);

        let logout = app
            .clone()
            .oneshot(authed("POST", "/api/auth/logout", &cookie))
            .await
            .unwrap();
        assert_eq!(logout.status(), StatusCode::NO_CONTENT);
        assert!(
            logout
                .headers()
                .get(header::SET_COOKIE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );

        let me = app
            .oneshot(authed("GET", "/api/auth/me", &cookie))
            .await
            .unwrap();
        assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn expired_session_is_rejected() {
        let state = test_state().await;
        let app = build_router(state.clone());
        let login = do_login(&app, "admin", PASSWORD).await;
        let cookie = cookie_of(&login);

        sqlx::query("UPDATE user_sessions SET expires_at = '2000-01-01T00:00:00.000Z'")
            .execute(&state.pool)
            .await
            .unwrap();

        let me = app
            .oneshot(authed("GET", "/api/auth/me", &cookie))
            .await
            .unwrap();
        assert_eq!(me.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn password_change_requires_current_password_and_rotates_it() {
        let app = build_router(test_state().await);
        let login = do_login(&app, "admin", PASSWORD).await;
        let cookie = cookie_of(&login);

        let wrong = app
            .clone()
            .oneshot(change_password_request(
                &cookie,
                "incorrecta",
                "nueva contraseña 123",
            ))
            .await
            .unwrap();
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);

        let ok = app
            .clone()
            .oneshot(change_password_request(
                &cookie,
                PASSWORD,
                "nueva contraseña 123",
            ))
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);

        let old = do_login(&app, "admin", PASSWORD).await;
        assert_eq!(old.status(), StatusCode::UNAUTHORIZED);

        let new = do_login(&app, "admin", "nueva contraseña 123").await;
        assert_eq!(new.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn foreign_origin_is_rejected() {
        let app = build_router(test_state().await);
        let request = with_connect_info(
            Request::builder()
                .method("POST")
                .uri("/api/auth/login")
                .header(header::HOST, "127.0.0.1:8080")
                .header(header::ORIGIN, "http://atacante.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({ "username": "admin", "password": PASSWORD }).to_string(),
                ))
                .unwrap(),
        );
        let response = app.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let body = body_json(response).await;
        assert_eq!(body["error"], "invalid_origin");
    }

    #[tokio::test]
    async fn must_change_password_flag_is_reported() {
        let app = build_router(test_state().await);
        let response = do_login(&app, "nuevo", PASSWORD).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = body_json(response).await;
        assert_eq!(body["user"]["must_change_password"], true);
    }
}
