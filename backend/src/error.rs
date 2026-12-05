use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug)]
pub enum ApiError {
    Unauthorized(&'static str),
    InvalidCredentials,
    #[allow(dead_code)] // usado por require_role en fases posteriores
    Forbidden(&'static str),
    #[allow(dead_code)] // usado por require_password_changed en fases posteriores
    PasswordChangeRequired,
    NotFound(&'static str),
    BadRequest(String),
    Conflict(String),
    TooManyRequests,
    Internal(anyhow::Error),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized(message) | Self::Forbidden(message) => write!(f, "{message}"),
            Self::InvalidCredentials => write!(f, "Credenciales inválidas"),
            Self::PasswordChangeRequired => write!(f, "Debe cambiar la contraseña"),
            Self::NotFound(message) => write!(f, "{message}"),
            Self::BadRequest(message) => write!(f, "{message}"),
            Self::Conflict(message) => write!(f, "{message}"),
            Self::TooManyRequests => write!(f, "Demasiados intentos"),
            Self::Internal(error) => write!(f, "Error interno: {error}"),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Unauthorized(message) => (
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                message.to_string(),
            ),
            Self::InvalidCredentials => (
                StatusCode::UNAUTHORIZED,
                "invalid_credentials",
                "Usuario o contraseña incorrectos".to_string(),
            ),
            Self::Forbidden(message) => (StatusCode::FORBIDDEN, "forbidden", message.to_string()),
            Self::PasswordChangeRequired => (
                StatusCode::FORBIDDEN,
                "password_change_required",
                "Debe cambiar la contraseña antes de continuar".to_string(),
            ),
            Self::BadRequest(message) => (StatusCode::BAD_REQUEST, "bad_request", message),
            Self::Conflict(message) => (StatusCode::CONFLICT, "conflict", message),
            Self::NotFound(message) => (StatusCode::NOT_FOUND, "not_found", message.to_string()),
            Self::TooManyRequests => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                "Demasiados intentos. Intente de nuevo más tarde.".to_string(),
            ),
            Self::Internal(error) => {
                tracing::error!(%error, "error interno");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Error interno del servidor".to_string(),
                )
            }
        };

        (status, Json(json!({ "error": code, "message": message }))).into_response()
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::Internal(error.into())
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}
