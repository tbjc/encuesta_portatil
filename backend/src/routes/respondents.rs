use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::audit;
use crate::auth::{self, AuthUser, Role, password};
use crate::error::ApiError;
use crate::routes::{PersonRef, page_headers, resolve_page};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct ListRespondentsQuery {
    q: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct CreateRespondentRequest {
    username: String,
    display_name: String,
    password: String,
}

#[derive(Serialize)]
pub struct CreatedRespondent {
    id: i64,
    username: String,
    display_name: String,
    must_change_password: bool,
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(filter): Query<ListRespondentsQuery>,
) -> Result<(HeaderMap, Json<Vec<PersonRef>>), ApiError> {
    user.require_password_changed()?;
    ensure_staff(&user)?;

    let (limit, offset) = resolve_page(filter.limit, filter.offset)?;
    let search = filter
        .q
        .as_deref()
        .map(str::trim)
        .filter(|term| !term.is_empty())
        .map(|term| format!("%{term}%"));

    let total: i64 = sqlx::query_scalar(
        "SELECT count(*)
         FROM users u
         JOIN user_roles ur ON ur.user_id = u.id
         JOIN roles r ON r.id = ur.role_id
         WHERE r.code = 'respondent' AND u.is_active = 1
           AND (? IS NULL
                OR u.username LIKE ?
                OR u.display_name LIKE ?)",
    )
    .bind(search.clone())
    .bind(search.clone())
    .bind(search.clone())
    .fetch_one(&state.pool)
    .await?;

    let rows = sqlx::query_as::<_, (i64, String, String)>(
        "SELECT u.id, u.username, u.display_name
         FROM users u
         JOIN user_roles ur ON ur.user_id = u.id
         JOIN roles r ON r.id = ur.role_id
         WHERE r.code = 'respondent' AND u.is_active = 1
           AND (? IS NULL
                OR u.username LIKE ?
                OR u.display_name LIKE ?)
         ORDER BY u.display_name COLLATE NOCASE, u.username COLLATE NOCASE
         LIMIT ? OFFSET ?",
    )
    .bind(search.clone())
    .bind(search.clone())
    .bind(search)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    Ok((
        page_headers(total),
        Json(
            rows.into_iter()
                .map(|(id, username, display_name)| PersonRef {
                    id,
                    username,
                    display_name,
                })
                .collect(),
        ),
    ))
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<CreateRespondentRequest>,
) -> Result<(StatusCode, Json<CreatedRespondent>), ApiError> {
    user.require_password_changed()?;
    ensure_staff(&user)?;

    let username = auth::validate_username(&body.username)?.to_string();
    let display_name = body.display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 100 {
        return Err(ApiError::BadRequest(
            "El nombre visible debe tener entre 1 y 100 caracteres".to_string(),
        ));
    }
    auth::validate_new_password(&body.password)?;
    let password_hash = password::hash_password(&body.password)?;
    let now = auth::now_timestamp();

    let mut transaction = state.pool.begin().await?;

    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE username = ?)")
        .bind(&username)
        .fetch_one(&mut *transaction)
        .await?;
    if exists {
        return Err(ApiError::Conflict(
            "El nombre de usuario ya existe".to_string(),
        ));
    }

    let inserted = sqlx::query(
        "INSERT INTO users
            (username, display_name, password_hash, must_change_password, created_by,
             created_at, updated_at)
         VALUES (?, ?, ?, 1, ?, ?, ?)",
    )
    .bind(&username)
    .bind(display_name)
    .bind(&password_hash)
    .bind(user.id)
    .bind(&now)
    .bind(&now)
    .execute(&mut *transaction)
    .await;

    let user_id = match inserted {
        Ok(result) => result.last_insert_rowid(),
        Err(error) if is_unique_violation(&error) => {
            return Err(ApiError::Conflict(
                "El nombre de usuario ya existe".to_string(),
            ));
        }
        Err(error) => return Err(error.into()),
    };

    // El rol se fuerza en el servidor: un registrador nunca crea cuentas privilegiadas.
    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id)
         SELECT ?, id FROM roles WHERE code = 'respondent'",
    )
    .bind(user_id)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "user.create",
        "user",
        Some(user_id),
        json!({
            "username": username,
            "role": "respondent",
            "created_by": user.id,
            "source": "api"
        }),
    )
    .await;

    Ok((
        StatusCode::CREATED,
        Json(CreatedRespondent {
            id: user_id,
            username,
            display_name: display_name.to_string(),
            must_change_password: true,
        }),
    ))
}

fn ensure_staff(user: &AuthUser) -> Result<(), ApiError> {
    if user.has_role(Role::Administrator) || user.has_role(Role::Registrar) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "No tiene permiso para gestionar respondedores",
        ))
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .is_some_and(|database| database.is_unique_violation())
}
