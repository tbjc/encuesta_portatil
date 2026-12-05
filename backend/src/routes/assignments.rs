use std::collections::HashSet;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::SqlitePool;

use crate::audit;
use crate::auth::{self, AuthUser, Role};
use crate::error::ApiError;
use crate::routes::{PersonRef, page_headers, resolve_page};
use crate::state::AppState;

const MAX_ASSIGNMENTS_PER_REQUEST: usize = 500;

const ASSIGNMENT_SELECT: &str = "
SELECT a.id,
       a.survey_id, s.title AS survey_title, s.status AS survey_status,
       s.start_at AS survey_start_at, s.end_at AS survey_end_at,
       s.closed_at AS survey_closed_at,
       a.survey_version_id, v.version_number,
       r.id AS respondent_id, r.username AS respondent_username,
       r.display_name AS respondent_display_name,
       ab.id AS assigned_by_id, ab.username AS assigned_by_username,
       ab.display_name AS assigned_by_display_name,
       a.attempt_number, a.status, a.assigned_at,
       a.started_at, a.completed_at, a.expired_at
FROM survey_assignments a
JOIN surveys s ON s.id = a.survey_id
JOIN survey_versions v ON v.id = a.survey_version_id
JOIN users r ON r.id = a.respondent_id
JOIN users ab ON ab.id = a.assigned_by
";

#[derive(Deserialize)]
pub struct CreateAssignmentsRequest {
    respondent_ids: Vec<i64>,
}

#[derive(Deserialize)]
pub struct ListAssignmentsQuery {
    survey_id: Option<i64>,
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Serialize)]
pub struct AssignmentSurvey {
    id: i64,
    title: String,
    status: String,
    start_at: String,
    end_at: String,
}

#[derive(Serialize)]
pub struct AssignmentDto {
    id: i64,
    survey: AssignmentSurvey,
    survey_version_id: i64,
    version_number: i64,
    respondent: PersonRef,
    assigned_by: PersonRef,
    attempt_number: i64,
    status: String,
    effective_status: String,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct AssignmentRow {
    id: i64,
    survey_id: i64,
    survey_title: String,
    survey_status: String,
    survey_start_at: String,
    survey_end_at: String,
    survey_closed_at: Option<String>,
    survey_version_id: i64,
    version_number: i64,
    respondent_id: i64,
    respondent_username: String,
    respondent_display_name: String,
    assigned_by_id: i64,
    assigned_by_username: String,
    assigned_by_display_name: String,
    attempt_number: i64,
    status: String,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
}

impl AssignmentRow {
    fn into_dto(self, now: &str) -> AssignmentDto {
        let effective_status = effective_status(
            &self.status,
            &self.survey_status,
            self.survey_closed_at.as_deref(),
            &self.survey_end_at,
            now,
        )
        .to_string();
        AssignmentDto {
            id: self.id,
            survey: AssignmentSurvey {
                id: self.survey_id,
                title: self.survey_title,
                status: self.survey_status,
                start_at: self.survey_start_at,
                end_at: self.survey_end_at,
            },
            survey_version_id: self.survey_version_id,
            version_number: self.version_number,
            respondent: PersonRef {
                id: self.respondent_id,
                username: self.respondent_username,
                display_name: self.respondent_display_name,
            },
            assigned_by: PersonRef {
                id: self.assigned_by_id,
                username: self.assigned_by_username,
                display_name: self.assigned_by_display_name,
            },
            attempt_number: self.attempt_number,
            status: self.status,
            effective_status,
            assigned_at: self.assigned_at,
            started_at: self.started_at,
            completed_at: self.completed_at,
            expired_at: self.expired_at,
        }
    }
}

#[derive(sqlx::FromRow)]
struct SurveyAccess {
    created_by: i64,
    status: String,
    current_version_id: Option<i64>,
    end_at: String,
    creator_is_admin: bool,
}

pub async fn create_for_survey(
    State(state): State<AppState>,
    user: AuthUser,
    Path(survey_id): Path<i64>,
    Json(body): Json<CreateAssignmentsRequest>,
) -> Result<(StatusCode, Json<Vec<AssignmentDto>>), ApiError> {
    user.require_password_changed()?;
    let survey = load_survey_access(&state.pool, survey_id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    ensure_can_assign(&user, &survey)?;

    if survey.status != "published" {
        return Err(ApiError::Conflict(
            "Solo se pueden asignar encuestas publicadas".to_string(),
        ));
    }
    let Some(version_id) = survey.current_version_id else {
        return Err(ApiError::Conflict(
            "La encuesta no tiene una versión publicada".to_string(),
        ));
    };
    let now = auth::now_timestamp();
    if survey.end_at <= now {
        return Err(ApiError::Conflict(
            "El plazo de la encuesta ya terminó".to_string(),
        ));
    }

    if body.respondent_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "Indique al menos un respondedor".to_string(),
        ));
    }
    if body.respondent_ids.len() > MAX_ASSIGNMENTS_PER_REQUEST {
        return Err(ApiError::BadRequest(format!(
            "No se pueden crear más de {MAX_ASSIGNMENTS_PER_REQUEST} asignaciones por solicitud"
        )));
    }
    let mut seen = HashSet::with_capacity(body.respondent_ids.len());
    for respondent_id in &body.respondent_ids {
        if *respondent_id <= 0 {
            return Err(ApiError::BadRequest(
                "Identificador de respondedor inválido".to_string(),
            ));
        }
        if !seen.insert(*respondent_id) {
            return Err(ApiError::BadRequest(
                "La lista de respondedores contiene duplicados".to_string(),
            ));
        }
    }

    let mut transaction = state.pool.begin().await?;
    let mut created_ids = Vec::with_capacity(body.respondent_ids.len());

    for respondent_id in &body.respondent_ids {
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM users u
                JOIN user_roles ur ON ur.user_id = u.id
                JOIN roles r ON r.id = ur.role_id
                WHERE u.id = ? AND u.is_active = 1 AND r.code = 'respondent'
            )",
        )
        .bind(respondent_id)
        .fetch_one(&mut *transaction)
        .await?;
        if !valid {
            return Err(ApiError::BadRequest(format!(
                "El respondedor {respondent_id} no existe, está inactivo o no tiene rol de respondedor"
            )));
        }

        // intento nuevo e independiente; nunca reutiliza ni copia el anterior
        let attempt_number: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(attempt_number), 0) + 1
             FROM survey_assignments
             WHERE survey_id = ? AND respondent_id = ?",
        )
        .bind(survey_id)
        .bind(respondent_id)
        .fetch_one(&mut *transaction)
        .await?;

        let result = sqlx::query(
            "INSERT INTO survey_assignments
                (survey_id, survey_version_id, respondent_id, assigned_by,
                 attempt_number, status, assigned_at)
             VALUES (?, ?, ?, ?, ?, 'pending', ?)",
        )
        .bind(survey_id)
        .bind(version_id)
        .bind(respondent_id)
        .bind(user.id)
        .bind(attempt_number)
        .bind(&now)
        .execute(&mut *transaction)
        .await?;
        let assignment_id = result.last_insert_rowid();

        sqlx::query(
            "INSERT INTO assignment_history
                (assignment_id, from_status, to_status, changed_by, note, changed_at)
             VALUES (?, NULL, 'pending', ?, 'Asignación creada', ?)",
        )
        .bind(assignment_id)
        .bind(user.id)
        .bind(&now)
        .execute(&mut *transaction)
        .await?;

        created_ids.push(assignment_id);
    }
    transaction.commit().await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "assignment.create",
        "survey",
        Some(survey_id),
        json!({
            "assignment_ids": created_ids,
            "survey_version_id": version_id
        }),
    )
    .await;

    let mut assignments = Vec::with_capacity(created_ids.len());
    for id in created_ids {
        if let Some(row) = load_row(&state.pool, id).await? {
            assignments.push(row.into_dto(&now));
        }
    }
    Ok((StatusCode::CREATED, Json(assignments)))
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(filter): Query<ListAssignmentsQuery>,
) -> Result<(HeaderMap, Json<Vec<AssignmentDto>>), ApiError> {
    user.require_password_changed()?;
    let (limit, offset) = resolve_page(filter.limit, filter.offset)?;

    let (rows, total) = if user.has_role(Role::Administrator) {
        let rows = sqlx::query_as::<_, AssignmentRow>(&format!(
            "{ASSIGNMENT_SELECT} WHERE (? IS NULL OR a.survey_id = ?)
             ORDER BY a.assigned_at DESC, a.id DESC
             LIMIT ? OFFSET ?"
        ))
        .bind(filter.survey_id)
        .bind(filter.survey_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;
        let total = sqlx::query_scalar(
            "SELECT count(*) FROM survey_assignments a
             WHERE (? IS NULL OR a.survey_id = ?)",
        )
        .bind(filter.survey_id)
        .bind(filter.survey_id)
        .fetch_one(&state.pool)
        .await?;
        (rows, total)
    } else if user.has_role(Role::Registrar) {
        let rows = sqlx::query_as::<_, AssignmentRow>(&format!(
            "{ASSIGNMENT_SELECT} WHERE a.assigned_by = ? AND (? IS NULL OR a.survey_id = ?)
             ORDER BY a.assigned_at DESC, a.id DESC
             LIMIT ? OFFSET ?"
        ))
        .bind(user.id)
        .bind(filter.survey_id)
        .bind(filter.survey_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;
        let total = sqlx::query_scalar(
            "SELECT count(*) FROM survey_assignments a
             WHERE a.assigned_by = ? AND (? IS NULL OR a.survey_id = ?)",
        )
        .bind(user.id)
        .bind(filter.survey_id)
        .bind(filter.survey_id)
        .fetch_one(&state.pool)
        .await?;
        (rows, total)
    } else {
        return Err(ApiError::Forbidden(
            "No tiene permiso para consultar asignaciones",
        ));
    };

    Ok((
        page_headers(total),
        Json(
            rows.into_iter()
                .map(|row| row.into_dto(&auth::now_timestamp()))
                .collect(),
        ),
    ))
}

pub async fn detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<AssignmentDto>, ApiError> {
    user.require_password_changed()?;
    let row = load_row(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Asignación no encontrada"))?;

    let allowed = user.has_role(Role::Administrator)
        || (user.has_role(Role::Registrar) && row.assigned_by_id == user.id)
        || (user.has_role(Role::Respondent) && row.respondent_id == user.id);
    if !allowed {
        return Err(ApiError::Forbidden("No tiene acceso a esta asignación"));
    }

    Ok(Json(row.into_dto(&auth::now_timestamp())))
}

fn ensure_can_assign(user: &AuthUser, survey: &SurveyAccess) -> Result<(), ApiError> {
    if user.has_role(Role::Administrator)
        || (user.has_role(Role::Registrar)
            && (survey.created_by == user.id || survey.creator_is_admin))
    {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "No puede asignar esta encuesta a respondedores",
        ))
    }
}

async fn load_survey_access(
    pool: &SqlitePool,
    survey_id: i64,
) -> Result<Option<SurveyAccess>, sqlx::Error> {
    sqlx::query_as::<_, SurveyAccess>(
        "SELECT s.created_by, s.status, s.current_version_id, s.end_at,
                EXISTS(
                    SELECT 1
                    FROM user_roles ur
                    JOIN roles r ON r.id = ur.role_id
                    WHERE ur.user_id = s.created_by AND r.code = 'administrator'
                ) AS creator_is_admin
         FROM surveys s
         WHERE s.id = ?",
    )
    .bind(survey_id)
    .fetch_optional(pool)
    .await
}

async fn load_row(pool: &SqlitePool, id: i64) -> Result<Option<AssignmentRow>, sqlx::Error> {
    sqlx::query_as::<_, AssignmentRow>(&format!("{ASSIGNMENT_SELECT} WHERE a.id = ?"))
        .bind(id)
        .fetch_optional(pool)
        .await
}

/// Derivado en lectura: un intento abierto de una encuesta cerrada o vencida
/// se muestra como `expired` aunque la fila aún diga `pending`/`in_progress`.
fn effective_status<'a>(
    stored: &'a str,
    survey_status: &str,
    closed_at: Option<&str>,
    end_at: &str,
    now: &str,
) -> &'a str {
    match stored {
        "completed" | "expired" => stored,
        _ if survey_status != "published" || closed_at.is_some() || end_at <= now => "expired",
        _ => stored,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        Router,
        body::Body,
        http::{HeaderMap, Request},
    };
    use http_body_util::BodyExt;
    use serde_json::{Value, json};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use tower::ServiceExt;

    use super::*;
    use crate::auth::limiter::LoginLimiter;
    use crate::db;
    use crate::routes::build_router;
    use crate::state::AppState;

    const FUTURE_START: &str = "2020-01-01T00:00:00.000Z";
    const FUTURE_END: &str = "2099-12-31T23:59:59.000Z";
    const PAST_START: &str = "2019-01-01T00:00:00.000Z";
    const PAST_END: &str = "2019-12-31T23:59:59.000Z";

    async fn test_state() -> AppState {
        let options = SqliteConnectOptions::new()
            .filename(":memory:")
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(options)
            .await
            .unwrap();
        db::migrate(&pool).await.unwrap();

        for (id, username, role, active) in [
            (1, "admin", "administrator", true),
            (2, "reg_a", "registrar", true),
            (3, "reg_b", "registrar", true),
            (4, "resp1", "respondent", true),
            (5, "resp2", "respondent", true),
            (6, "resp_off", "respondent", false),
        ] {
            sqlx::query(
                "INSERT INTO users (id, username, display_name, password_hash, is_active)
                 VALUES (?, ?, ?, 'x', ?)",
            )
            .bind(id)
            .bind(username)
            .bind(username)
            .bind(active)
            .execute(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO user_roles (user_id, role_id)
                 SELECT ?, id FROM roles WHERE code = ?",
            )
            .bind(id)
            .bind(role)
            .execute(&pool)
            .await
            .unwrap();
        }

        for (id, token) in [
            (1, "admin-token"),
            (2, "reg-a-token"),
            (3, "reg-b-token"),
            (4, "resp1-token"),
            (5, "resp2-token"),
        ] {
            sqlx::query(
                "INSERT INTO user_sessions (token_hash, user_id, expires_at)
                 VALUES (?, ?, '2099-01-01T00:00:00.000Z')",
            )
            .bind(crate::auth::hash_token(token))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }

        seed_survey(&pool, 1, 1, "published", FUTURE_START, FUTURE_END).await;
        seed_survey(&pool, 2, 3, "published", FUTURE_START, FUTURE_END).await;
        seed_survey(&pool, 3, 1, "draft", FUTURE_START, FUTURE_END).await;
        seed_survey(&pool, 4, 1, "published", PAST_START, PAST_END).await;

        AppState {
            pool,
            limiter: Arc::new(LoginLimiter::default()),
        }
    }

    async fn seed_survey(
        pool: &sqlx::SqlitePool,
        survey_id: i64,
        created_by: i64,
        status: &str,
        start_at: &str,
        end_at: &str,
    ) {
        sqlx::query(
            "INSERT INTO surveys (id, created_by, title, status, start_at, end_at)
             VALUES (?, ?, ?, 'draft', ?, ?)",
        )
        .bind(survey_id)
        .bind(created_by)
        .bind(format!("Encuesta {survey_id}"))
        .bind(start_at)
        .bind(end_at)
        .execute(pool)
        .await
        .unwrap();

        let version_status = if status == "draft" {
            "draft"
        } else {
            "published"
        };
        sqlx::query(
            "INSERT INTO survey_versions
                (id, survey_id, version_number, status, title, created_by, published_at)
             VALUES (?, ?, 1, ?, ?, ?, ?)",
        )
        .bind(survey_id)
        .bind(survey_id)
        .bind(version_status)
        .bind(format!("Encuesta {survey_id}"))
        .bind(created_by)
        .bind((status != "draft").then_some("2020-01-01T00:00:00.000Z"))
        .execute(pool)
        .await
        .unwrap();

        if status != "draft" {
            sqlx::query(
                "UPDATE surveys SET status = 'published', current_version_id = ?
                 WHERE id = ?",
            )
            .bind(survey_id)
            .bind(survey_id)
            .execute(pool)
            .await
            .unwrap();
        }
    }

    fn request(method: &str, uri: &str, token: Option<&str>, body: Option<Value>) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:8080");
        if let Some(token) = token {
            builder = builder.header("cookie", format!("encuestas_session={token}"));
        }
        let body = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        builder.body(body).unwrap()
    }

    async fn send_with_headers(
        app: &Router,
        request: Request<Body>,
    ) -> (StatusCode, HeaderMap, Value) {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, headers, body)
    }

    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
        let (status, _, body) = send_with_headers(app, request).await;
        (status, body)
    }

    async fn assign(
        app: &Router,
        token: &str,
        survey_id: i64,
        respondent_ids: &[i64],
    ) -> (StatusCode, Value) {
        send(
            app,
            request(
                "POST",
                &format!("/api/surveys/{survey_id}/assignments"),
                Some(token),
                Some(json!({ "respondent_ids": respondent_ids })),
            ),
        )
        .await
    }

    fn usernames(value: &Value) -> Vec<String> {
        let mut names = value
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["username"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[tokio::test]
    async fn assigning_twice_creates_independent_attempts_without_copying_answers() {
        let state = test_state().await;
        let app = build_router(state.clone());

        let (status, first) = assign(&app, "reg-a-token", 1, &[4]).await;
        assert_eq!(status, StatusCode::CREATED, "{first}");
        assert_eq!(first[0]["attempt_number"], 1);
        assert_eq!(first[0]["status"], "pending");
        assert_eq!(first[0]["respondent"]["username"], "resp1");
        assert_eq!(first[0]["survey_version_id"], 1);
        let first_id = first[0]["id"].as_i64().unwrap();

        let (status, second) = assign(&app, "reg-a-token", 1, &[4]).await;
        assert_eq!(status, StatusCode::CREATED, "{second}");
        assert_eq!(second[0]["attempt_number"], 2);
        assert_ne!(second[0]["id"].as_i64().unwrap(), first_id);

        let rows = sqlx::query_as::<_, (i64, i64, String)>(
            "SELECT id, attempt_number, status FROM survey_assignments
             ORDER BY attempt_number",
        )
        .fetch_all(&state.pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0], (first_id, 1, "pending".to_string()));
        assert_eq!(rows[1].1, 2);

        let responses: i64 = sqlx::query_scalar("SELECT count(*) FROM responses")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(responses, 0, "reasignar no copia respuestas");
    }

    #[tokio::test]
    async fn registrar_only_sees_and_reads_assignments_they_created() {
        let app = build_router(test_state().await);
        let (status, created) = assign(&app, "reg-a-token", 1, &[4]).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let id = created[0]["id"].as_i64().unwrap();
        let uri = format!("/api/assignments/{id}");

        let (_, list_b) = send(
            &app,
            request("GET", "/api/assignments", Some("reg-b-token"), None),
        )
        .await;
        assert_eq!(list_b, json!([]));

        let (status, list_a) = send(
            &app,
            request("GET", "/api/assignments", Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list_a.as_array().unwrap().len(), 1);

        let (status, list_admin) = send(
            &app,
            request("GET", "/api/assignments", Some("admin-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(list_admin.as_array().unwrap().len(), 1);

        let (status, _) = send(&app, request("GET", &uri, Some("reg-b-token"), None)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = send(&app, request("GET", &uri, Some("reg-a-token"), None)).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send(&app, request("GET", &uri, Some("admin-token"), None)).await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = send(&app, request("GET", &uri, Some("resp1-token"), None)).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "el respondedor ve su propio intento"
        );
        let (status, _) = send(&app, request("GET", &uri, Some("resp2-token"), None)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn registrar_cannot_assign_invisible_surveys_and_invalid_targets_are_rejected() {
        let app = build_router(test_state().await);

        let (status, _) = assign(&app, "reg-a-token", 2, &[4]).await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "reg_a no puede asignar una encuesta de reg_b"
        );

        let (status, _) = assign(&app, "admin-token", 3, &[4]).await;
        assert_eq!(status, StatusCode::CONFLICT, "borrador no asignable");

        let (status, _) = assign(&app, "admin-token", 4, &[4]).await;
        assert_eq!(status, StatusCode::CONFLICT, "plazo vencido");

        let (status, _) = assign(&app, "admin-token", 1, &[6]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "respondedor inactivo");

        let (status, _) = assign(&app, "admin-token", 1, &[1]).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "un administrador no es respondedor"
        );

        let (status, _) = assign(&app, "admin-token", 1, &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = assign(&app, "admin-token", 1, &[4, 4]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "duplicados en la lista");
    }

    #[tokio::test]
    async fn different_registrars_can_assign_the_same_admin_survey_independently() {
        let app = build_router(test_state().await);

        let (status, first) = assign(&app, "reg-a-token", 1, &[4]).await;
        assert_eq!(status, StatusCode::CREATED, "{first}");
        assert_eq!(first[0]["attempt_number"], 1);

        let (status, second) = assign(&app, "reg-b-token", 1, &[4]).await;
        assert_eq!(status, StatusCode::CREATED, "{second}");
        assert_eq!(second[0]["attempt_number"], 2);
        assert_eq!(second[0]["assigned_by"]["username"], "reg_b");

        let (_, list_a) = send(
            &app,
            request("GET", "/api/assignments", Some("reg-a-token"), None),
        )
        .await;
        let (_, list_b) = send(
            &app,
            request("GET", "/api/assignments", Some("reg-b-token"), None),
        )
        .await;
        let (_, list_admin) = send(
            &app,
            request("GET", "/api/assignments", Some("admin-token"), None),
        )
        .await;
        assert_eq!(list_a.as_array().unwrap().len(), 1);
        assert_eq!(list_b.as_array().unwrap().len(), 1);
        assert_eq!(list_admin.as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn respondent_cannot_list_all_assignments() {
        let app = build_router(test_state().await);
        let (status, _) = send(
            &app,
            request("GET", "/api/assignments", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn registrar_creates_respondents_with_only_respondent_role() {
        let state = test_state().await;
        let app = build_router(state.clone());

        let payload = json!({
            "username": "nuevo",
            "display_name": "Nuevo Respondedor",
            "password": "temporal123"
        });
        let (status, body) = send(
            &app,
            request(
                "POST",
                "/api/respondents",
                Some("reg-a-token"),
                Some(payload.clone()),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert_eq!(body["must_change_password"], true);
        let id = body["id"].as_i64().unwrap();

        let roles: Vec<String> = sqlx::query_scalar(
            "SELECT r.code FROM user_roles ur JOIN roles r ON r.id = ur.role_id
             WHERE ur.user_id = ?",
        )
        .bind(id)
        .fetch_all(&state.pool)
        .await
        .unwrap();
        assert_eq!(roles, vec!["respondent".to_string()]);

        let (created_by, must_change): (Option<i64>, bool) =
            sqlx::query_as("SELECT created_by, must_change_password FROM users WHERE id = ?")
                .bind(id)
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(created_by, Some(2));
        assert!(must_change);

        let (status, _) = send(
            &app,
            request(
                "POST",
                "/api/respondents",
                Some("admin-token"),
                Some(payload),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "usuario duplicado");

        let (status, _) = send(
            &app,
            request(
                "POST",
                "/api/respondents",
                Some("resp1-token"),
                Some(json!({
                    "username": "otro",
                    "display_name": "Otro",
                    "password": "temporal123"
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn respondents_endpoint_lists_only_active_respondents_for_staff() {
        let app = build_router(test_state().await);

        for token in ["admin-token", "reg-a-token"] {
            let (status, body) =
                send(&app, request("GET", "/api/respondents", Some(token), None)).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(usernames(&body), vec!["resp1", "resp2"]);
        }

        let (status, _) = send(
            &app,
            request("GET", "/api/respondents", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn past_survey_reports_effective_status_without_rewriting_the_row() {
        let state = test_state().await;
        let app = build_router(state.clone());
        sqlx::query(
            "INSERT INTO survey_assignments
                (id, survey_id, survey_version_id, respondent_id, assigned_by,
                 attempt_number, status, assigned_at)
             VALUES (1, 4, 4, 4, 1, 1, 'in_progress', '2020-01-01T00:00:00.000Z')",
        )
        .execute(&state.pool)
        .await
        .unwrap();

        let (status, body) = send(
            &app,
            request("GET", "/api/assignments/1", Some("admin-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "in_progress");
        assert_eq!(body["effective_status"], "expired");

        let stored: String =
            sqlx::query_scalar("SELECT status FROM survey_assignments WHERE id = 1")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(
            stored, "in_progress",
            "la lectura no persiste el vencimiento"
        );
    }

    #[tokio::test]
    async fn assignment_list_paginates_and_rejects_bad_page_params() {
        let app = build_router(test_state().await);
        let (status, created) = assign(&app, "admin-token", 1, &[4, 5]).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");

        let (status, headers, page) = send_with_headers(
            &app,
            request(
                "GET",
                "/api/assignments?limit=1&offset=1",
                Some("admin-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["x-total-count"], "2");
        assert_eq!(page.as_array().unwrap().len(), 1);
        assert_eq!(page[0]["id"], 1, "orden descendente por id, offset 1");

        for query in ["limit=0", "limit=201", "offset=-1"] {
            let (status, _, _) = send_with_headers(
                &app,
                request(
                    "GET",
                    &format!("/api/assignments?{query}"),
                    Some("admin-token"),
                    None,
                ),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        }
    }

    #[tokio::test]
    async fn respondents_list_paginates_and_reports_total() {
        let app = build_router(test_state().await);
        let (status, headers, page) = send_with_headers(
            &app,
            request(
                "GET",
                "/api/respondents?limit=1&offset=1",
                Some("reg-a-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["x-total-count"], "2");
        assert_eq!(page.as_array().unwrap().len(), 1);
        assert_eq!(page[0]["username"], "resp2");
    }
}
