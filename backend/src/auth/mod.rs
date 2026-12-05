pub mod limiter;
pub mod origin;
pub mod password;

use std::sync::OnceLock;

use axum::{
    extract::FromRequestParts,
    http::request::Parts,
    http::{HeaderMap, header},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::SqlitePool;

use crate::error::ApiError;
use crate::state::AppState;

pub const SESSION_COOKIE: &str = "encuestas_session";
const SESSION_TTL_HOURS: i64 = 12;
const MIN_PASSWORD_CHARS: usize = 8;
const MAX_PASSWORD_CHARS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Administrator,
    Registrar,
    Respondent,
}

impl Role {
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "administrator" => Some(Self::Administrator),
            "registrar" => Some(Self::Registrar),
            "respondent" => Some(Self::Respondent),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub roles: Vec<Role>,
    pub must_change_password: bool,
    pub hide_countdown: bool,
}

#[allow(dead_code)] // helpers de autorización usados en las fases de encuestas y asignaciones
impl AuthUser {
    pub fn has_role(&self, role: Role) -> bool {
        self.roles.contains(&role)
    }

    pub fn require_role(&self, role: Role) -> Result<(), ApiError> {
        if self.has_role(role) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(
                "No tiene permiso para realizar esta operación",
            ))
        }
    }

    pub fn require_password_changed(&self) -> Result<(), ApiError> {
        if self.must_change_password {
            Err(ApiError::PasswordChangeRequired)
        } else {
            Ok(())
        }
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = session_token(&parts.headers)
            .ok_or(ApiError::Unauthorized("Se requiere una sesión iniciada"))?;
        load_session_user(&state.pool, token)
            .await?
            .ok_or(ApiError::Unauthorized("Sesión inválida o vencida"))
    }
}

pub async fn load_session_user(
    pool: &SqlitePool,
    token: &str,
) -> Result<Option<AuthUser>, sqlx::Error> {
    if token.len() > 128 {
        return Ok(None);
    }

    let token_hash = hash_token(token);
    let now = now_timestamp();
    let row = sqlx::query_as::<_, (i64, String, String, bool, bool)>(
        "SELECT u.id, u.username, u.display_name, u.must_change_password, u.hide_countdown
         FROM user_sessions s
         JOIN users u ON u.id = s.user_id
         WHERE s.token_hash = ?
           AND s.revoked_at IS NULL
           AND s.expires_at > ?
           AND u.is_active = 1",
    )
    .bind(&token_hash)
    .bind(&now)
    .fetch_optional(pool)
    .await?;

    let Some((id, username, display_name, must_change_password, hide_countdown)) = row else {
        return Ok(None);
    };

    let role_codes = sqlx::query_scalar::<_, String>(
        "SELECT r.code
         FROM user_roles ur
         JOIN roles r ON r.id = ur.role_id
         WHERE ur.user_id = ?",
    )
    .bind(id)
    .fetch_all(pool)
    .await?;

    let roles = role_codes
        .iter()
        .filter_map(|code| Role::from_code(code))
        .collect();

    Ok(Some(AuthUser {
        id,
        username,
        display_name,
        roles,
        must_change_password,
        hide_countdown,
    }))
}

pub fn session_token(headers: &HeaderMap) -> Option<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name.trim() == SESSION_COOKIE).then_some(value.trim())
        })
}

pub fn session_cookie(token: &str) -> String {
    format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={}",
        SESSION_TTL_HOURS * 3600
    )
}

pub fn expired_session_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0")
}

pub fn generate_token() -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};

    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash_token(token: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(token.as_bytes()))
}

pub fn session_expiry() -> DateTime<Utc> {
    Utc::now() + Duration::hours(SESSION_TTL_HOURS)
}

pub fn timestamp(moment: DateTime<Utc>) -> String {
    moment.to_rfc3339_opts(SecondsFormat::Millis, true)
}

pub fn now_timestamp() -> String {
    timestamp(Utc::now())
}

pub fn validate_username(username: &str) -> Result<&str, ApiError> {
    let username = username.trim();
    let chars = username.chars().count();
    if !(3..=64).contains(&chars) {
        return Err(ApiError::BadRequest(
            "El usuario debe tener entre 3 y 64 caracteres".to_string(),
        ));
    }
    if !username
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'))
    {
        return Err(ApiError::BadRequest(
            "El usuario solo admite letras, números, punto, guion y guion bajo".to_string(),
        ));
    }
    Ok(username)
}

pub fn validate_new_password(password: &str) -> Result<(), ApiError> {
    let chars = password.chars().count();
    if !(MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&chars) {
        return Err(ApiError::BadRequest(format!(
            "La contraseña debe tener entre {MIN_PASSWORD_CHARS} y {MAX_PASSWORD_CHARS} caracteres"
        )));
    }
    Ok(())
}

/// Hash de relleno para que un usuario inexistente cueste lo mismo que uno válido.
pub fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        password::hash_password("hash-de-relleno-para-tiempos")
            .expect("el hash de relleno debe generarse")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(roles: Vec<Role>, must_change_password: bool) -> AuthUser {
        AuthUser {
            id: 1,
            username: "ana".to_string(),
            display_name: "Ana".to_string(),
            roles,
            must_change_password,
            hide_countdown: false,
        }
    }

    #[test]
    fn validates_usernames() {
        assert_eq!(validate_username("  ana.perez ").unwrap(), "ana.perez");
        assert!(validate_username("ab").is_err());
        assert!(validate_username("con espacio").is_err());
        assert!(validate_username("ñandú").is_err());
    }

    #[test]
    fn validates_password_length() {
        assert!(validate_new_password("12345678").is_ok());
        assert!(validate_new_password("1234567").is_err());
        assert!(validate_new_password(&"x".repeat(129)).is_err());
    }

    #[test]
    fn enforces_roles() {
        let admin = user(vec![Role::Administrator], false);
        assert!(admin.require_role(Role::Administrator).is_ok());
        assert!(admin.require_role(Role::Registrar).is_err());

        let registrar = user(vec![Role::Registrar], false);
        assert!(registrar.require_role(Role::Administrator).is_err());
    }

    #[test]
    fn enforces_password_change() {
        assert!(
            user(vec![Role::Respondent], true)
                .require_password_changed()
                .is_err()
        );
        assert!(
            user(vec![Role::Respondent], false)
                .require_password_changed()
                .is_ok()
        );
    }

    #[test]
    fn parses_cookie_header() {
        let mut headers = HeaderMap::new();
        headers.append(
            header::COOKIE,
            "tema=oscuro; encuestas_session=abc123; otra=1"
                .parse()
                .unwrap(),
        );
        assert_eq!(session_token(&headers), Some("abc123"));

        headers.remove(header::COOKIE);
        assert_eq!(session_token(&headers), None);
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        let first = generate_token();
        let second = generate_token();
        assert_ne!(first, second);
        assert_ne!(hash_token(&first), first);
        assert_eq!(hash_token(&first), hash_token(&first));
    }
}
