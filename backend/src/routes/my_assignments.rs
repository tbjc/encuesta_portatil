use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use crate::auth::{self, AuthUser, Role};
use crate::error::ApiError;
use crate::routes::{page_headers, resolve_page};
use crate::state::AppState;

const MAX_SHORT_TEXT: usize = 1_000;
const MAX_LONG_TEXT: usize = 20_000;

#[derive(Deserialize)]
pub struct ListMyAssignmentsQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct SaveAnswerRequest {
    value_text: Option<String>,
    #[serde(default)]
    option_ids: Vec<i64>,
}

#[derive(Serialize)]
pub struct SurveyRef {
    id: i64,
    title: String,
    description: Option<String>,
    status: String,
    start_at: String,
    end_at: String,
    closed_at: Option<String>,
}

#[derive(Serialize)]
pub struct MyAssignmentSummary {
    id: i64,
    survey: SurveyRef,
    attempt_number: i64,
    status: String,
    can_answer: bool,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
}

#[derive(Serialize)]
pub struct OptionRef {
    id: i64,
    position: i64,
    label: String,
}

#[derive(Serialize)]
pub struct AnswerDto {
    value_text: Option<String>,
    option_ids: Vec<i64>,
    saved_at: String,
}

#[derive(Serialize)]
pub struct QuestionWithAnswer {
    id: i64,
    position: i64,
    kind: String,
    prompt: String,
    help_text: Option<String>,
    is_required: bool,
    options: Vec<OptionRef>,
    answer: Option<AnswerDto>,
}

#[derive(Serialize)]
pub struct MyAssignmentDetail {
    id: i64,
    survey: SurveyRef,
    survey_version_id: i64,
    version_number: i64,
    attempt_number: i64,
    status: String,
    can_answer: bool,
    server_time: String,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
    questions: Vec<QuestionWithAnswer>,
}

#[derive(Serialize)]
pub struct SavedAnswer {
    assignment_id: i64,
    question_id: i64,
    saved_at: String,
    status: String,
}

#[derive(Serialize)]
pub struct SubmitResult {
    assignment_id: i64,
    status: String,
    submitted_at: String,
}

#[derive(sqlx::FromRow)]
struct AssignmentContext {
    id: i64,
    survey_version_id: i64,
    version_number: i64,
    respondent_id: i64,
    attempt_number: i64,
    status: String,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
    survey_id: i64,
    title: String,
    description: Option<String>,
    survey_status: String,
    start_at: String,
    end_at: String,
    closed_at: Option<String>,
}

impl AssignmentContext {
    fn survey_ref(&self) -> SurveyRef {
        SurveyRef {
            id: self.survey_id,
            title: self.title.clone(),
            description: self.description.clone(),
            status: self.survey_status.clone(),
            start_at: self.start_at.clone(),
            end_at: self.end_at.clone(),
            closed_at: self.closed_at.clone(),
        }
    }
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(page): Query<ListMyAssignmentsQuery>,
) -> Result<(HeaderMap, Json<Vec<MyAssignmentSummary>>), ApiError> {
    user.require_password_changed()?;
    user.require_role(Role::Respondent)?;

    let (limit, offset) = resolve_page(page.limit, page.offset)?;
    let total: i64 =
        sqlx::query_scalar("SELECT count(*) FROM survey_assignments WHERE respondent_id = ?")
            .bind(user.id)
            .fetch_one(&state.pool)
            .await?;

    let rows = sqlx::query_as::<_, AssignmentContext>(
        "SELECT a.id, a.survey_version_id, v.version_number, a.respondent_id,
                a.attempt_number, a.status, a.assigned_at, a.started_at,
                a.completed_at, a.expired_at,
                s.id AS survey_id, s.title, s.description,
                s.status AS survey_status, s.start_at, s.end_at, s.closed_at
         FROM survey_assignments a
         JOIN surveys s ON s.id = a.survey_id
         JOIN survey_versions v ON v.id = a.survey_version_id
         WHERE a.respondent_id = ?
         ORDER BY a.assigned_at DESC, a.id DESC
         LIMIT ? OFFSET ?",
    )
    .bind(user.id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let now = auth::now_timestamp();
    Ok((
        page_headers(total),
        Json(
            rows.into_iter()
                .map(|row| {
                    let status = effective_status(&row.status, &row, &now);
                    MyAssignmentSummary {
                        id: row.id,
                        survey: row.survey_ref(),
                        attempt_number: row.attempt_number,
                        status: status.to_string(),
                        can_answer: can_answer(&row, status, &now),
                        assigned_at: row.assigned_at,
                        started_at: row.started_at,
                        completed_at: row.completed_at,
                        expired_at: row.expired_at,
                    }
                })
                .collect(),
        ),
    ))
}

pub async fn detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<MyAssignmentDetail>, ApiError> {
    user.require_password_changed()?;
    user.require_role(Role::Respondent)?;

    let context = load_context(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Asignación no encontrada"))?;
    ensure_owner(&context, &user)?;

    let now = auth::now_timestamp();
    let status = effective_status(&context.status, &context, &now);
    let questions = load_questions(&state.pool, &context).await?;

    Ok(Json(MyAssignmentDetail {
        id: context.id,
        survey: context.survey_ref(),
        survey_version_id: context.survey_version_id,
        version_number: context.version_number,
        attempt_number: context.attempt_number,
        status: status.to_string(),
        can_answer: can_answer(&context, status, &now),
        server_time: now,
        assigned_at: context.assigned_at.clone(),
        started_at: context.started_at.clone(),
        completed_at: context.completed_at.clone(),
        expired_at: context.expired_at.clone(),
        questions,
    }))
}

pub async fn save_answer(
    State(state): State<AppState>,
    user: AuthUser,
    Path((assignment_id, question_id)): Path<(i64, i64)>,
    Json(body): Json<SaveAnswerRequest>,
) -> Result<Json<SavedAnswer>, ApiError> {
    user.require_password_changed()?;
    user.require_role(Role::Respondent)?;

    let context = load_context(&state.pool, assignment_id)
        .await?
        .ok_or(ApiError::NotFound("Asignación no encontrada"))?;
    ensure_owner(&context, &user)?;

    let now = auth::now_timestamp();
    ensure_writable(&state.pool, &context, &now).await?;

    let kind: Option<String> =
        sqlx::query_scalar("SELECT kind FROM questions WHERE id = ? AND survey_version_id = ?")
            .bind(question_id)
            .bind(context.survey_version_id)
            .fetch_optional(&state.pool)
            .await?;
    let kind = kind.ok_or(ApiError::NotFound(
        "Pregunta no encontrada en esta encuesta",
    ))?;

    let available: HashSet<i64> =
        sqlx::query_scalar("SELECT id FROM question_options WHERE question_id = ?")
            .bind(question_id)
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .collect();

    let text = body.value_text.filter(|value| !value.trim().is_empty());
    let mut option_ids = body.option_ids;
    option_ids.sort_unstable();
    option_ids.dedup();

    let is_text = matches!(kind.as_str(), "short_text" | "long_text");
    if is_text {
        if !option_ids.is_empty() {
            return Err(ApiError::BadRequest(
                "Una pregunta de texto no admite opciones".to_string(),
            ));
        }
        if let Some(value) = &text {
            let max = if kind == "short_text" {
                MAX_SHORT_TEXT
            } else {
                MAX_LONG_TEXT
            };
            if value.chars().count() > max {
                return Err(ApiError::BadRequest(format!(
                    "La respuesta no puede superar {max} caracteres"
                )));
            }
        }
    } else {
        if text.is_some() {
            return Err(ApiError::BadRequest(
                "Una pregunta de opción no admite texto libre".to_string(),
            ));
        }
        if kind == "single_choice" && option_ids.len() > 1 {
            return Err(ApiError::BadRequest(
                "La pregunta admite una sola opción".to_string(),
            ));
        }
        for option_id in &option_ids {
            if !available.contains(option_id) {
                return Err(ApiError::BadRequest(
                    "La opción no pertenece a esta pregunta".to_string(),
                ));
            }
        }
    }

    let clear = if is_text {
        text.is_none()
    } else {
        option_ids.is_empty()
    };

    let mut transaction = state.pool.begin().await?;
    let existing: Option<i64> =
        sqlx::query_scalar("SELECT id FROM responses WHERE assignment_id = ?")
            .bind(assignment_id)
            .fetch_optional(&mut *transaction)
            .await?;

    let mut status = effective_status(&context.status, &context, &now).to_string();

    if clear {
        if let Some(response_id) = existing {
            sqlx::query("DELETE FROM response_answers WHERE response_id = ? AND question_id = ?")
                .bind(response_id)
                .bind(question_id)
                .execute(&mut *transaction)
                .await?;
            touch_response(&mut transaction, response_id, &now).await?;
            status = "in_progress".to_string();
        }
    } else {
        let response_id = match existing {
            Some(id) => id,
            None => {
                sqlx::query(
                    "INSERT INTO responses
                        (assignment_id, survey_version_id, status, created_at, updated_at)
                     VALUES (?, ?, 'in_progress', ?, ?)
                     ON CONFLICT(assignment_id) DO NOTHING",
                )
                .bind(assignment_id)
                .bind(context.survey_version_id)
                .bind(&now)
                .bind(&now)
                .execute(&mut *transaction)
                .await?;
                sqlx::query_scalar("SELECT id FROM responses WHERE assignment_id = ?")
                    .bind(assignment_id)
                    .fetch_one(&mut *transaction)
                    .await?
            }
        };

        let updated = sqlx::query(
            "UPDATE survey_assignments
             SET status = 'in_progress', started_at = COALESCE(started_at, ?)
             WHERE id = ? AND status = 'pending'",
        )
        .bind(&now)
        .bind(assignment_id)
        .execute(&mut *transaction)
        .await?;
        if updated.rows_affected() > 0 {
            sqlx::query(
                "INSERT INTO assignment_history
                    (assignment_id, from_status, to_status, changed_by, note, changed_at)
                 VALUES (?, 'pending', 'in_progress', ?, 'Primer guardado', ?)",
            )
            .bind(assignment_id)
            .bind(user.id)
            .bind(&now)
            .execute(&mut *transaction)
            .await?;
        }

        if is_text {
            sqlx::query(
                "INSERT INTO response_answers
                    (response_id, survey_version_id, question_id, value_text, updated_at)
                 VALUES (?, ?, ?, ?, ?)
                 ON CONFLICT(response_id, question_id)
                 DO UPDATE SET value_text = excluded.value_text,
                               updated_at = excluded.updated_at",
            )
            .bind(response_id)
            .bind(context.survey_version_id)
            .bind(question_id)
            .bind(&text)
            .bind(&now)
            .execute(&mut *transaction)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO response_answers
                    (response_id, survey_version_id, question_id, value_text, updated_at)
                 VALUES (?, ?, ?, NULL, ?)
                 ON CONFLICT(response_id, question_id)
                 DO UPDATE SET value_text = NULL, updated_at = excluded.updated_at",
            )
            .bind(response_id)
            .bind(context.survey_version_id)
            .bind(question_id)
            .bind(&now)
            .execute(&mut *transaction)
            .await?;

            let answer_id: i64 = sqlx::query_scalar(
                "SELECT id FROM response_answers
                 WHERE response_id = ? AND question_id = ?",
            )
            .bind(response_id)
            .bind(question_id)
            .fetch_one(&mut *transaction)
            .await?;
            sqlx::query(
                "DELETE FROM response_answer_options
                 WHERE answer_id = ? AND question_id = ?",
            )
            .bind(answer_id)
            .bind(question_id)
            .execute(&mut *transaction)
            .await?;
            for option_id in &option_ids {
                sqlx::query(
                    "INSERT INTO response_answer_options (answer_id, question_id, option_id)
                     VALUES (?, ?, ?)",
                )
                .bind(answer_id)
                .bind(question_id)
                .bind(option_id)
                .execute(&mut *transaction)
                .await?;
            }
        }

        touch_response(&mut transaction, response_id, &now).await?;
        status = "in_progress".to_string();
    }

    transaction.commit().await?;

    Ok(Json(SavedAnswer {
        assignment_id,
        question_id,
        saved_at: now,
        status,
    }))
}

pub async fn submit(
    State(state): State<AppState>,
    user: AuthUser,
    Path(assignment_id): Path<i64>,
) -> Result<Json<SubmitResult>, ApiError> {
    user.require_password_changed()?;
    user.require_role(Role::Respondent)?;

    let context = load_context(&state.pool, assignment_id)
        .await?
        .ok_or(ApiError::NotFound("Asignación no encontrada"))?;
    ensure_owner(&context, &user)?;

    let now = auth::now_timestamp();
    ensure_writable(&state.pool, &context, &now).await?;

    let response_id: Option<i64> =
        sqlx::query_scalar("SELECT id FROM responses WHERE assignment_id = ?")
            .bind(assignment_id)
            .fetch_optional(&state.pool)
            .await?;

    let answers = match response_id {
        Some(response_id) => load_answers(&state.pool, response_id).await?,
        None => HashMap::new(),
    };

    let required = sqlx::query_as::<_, (i64, String)>(
        "SELECT id, kind FROM questions
         WHERE survey_version_id = ? AND is_required = 1",
    )
    .bind(context.survey_version_id)
    .fetch_all(&state.pool)
    .await?;

    let missing = required
        .iter()
        .filter(|(question_id, kind)| {
            let Some((text, options)) = answers.get(question_id) else {
                return true;
            };
            match kind.as_str() {
                "short_text" | "long_text" => {
                    text.as_deref().is_none_or(|value| value.trim().is_empty())
                }
                "single_choice" => options.len() != 1,
                _ => options.is_empty(),
            }
        })
        .count();
    if missing > 0 {
        return Err(ApiError::BadRequest(format!(
            "Faltan {missing} preguntas obligatorias por responder"
        )));
    }

    let mut transaction = state.pool.begin().await?;

    match response_id {
        Some(response_id) => {
            sqlx::query(
                "UPDATE responses
                 SET status = 'completed', submitted_at = ?, updated_at = ?
                 WHERE id = ? AND status = 'in_progress'",
            )
            .bind(&now)
            .bind(&now)
            .bind(response_id)
            .execute(&mut *transaction)
            .await?;
        }
        None => {
            sqlx::query(
                "INSERT INTO responses
                    (assignment_id, survey_version_id, status, created_at, updated_at, submitted_at)
                 VALUES (?, ?, 'completed', ?, ?, ?)
                 ON CONFLICT(assignment_id) DO NOTHING",
            )
            .bind(assignment_id)
            .bind(context.survey_version_id)
            .bind(&now)
            .bind(&now)
            .bind(&now)
            .execute(&mut *transaction)
            .await?;
        }
    }

    let updated = sqlx::query(
        "UPDATE survey_assignments
         SET status = 'completed', completed_at = ?
         WHERE id = ? AND status IN ('pending', 'in_progress')",
    )
    .bind(&now)
    .bind(assignment_id)
    .execute(&mut *transaction)
    .await?;
    if updated.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "La asignación ya fue enviada o venció".to_string(),
        ));
    }

    sqlx::query(
        "INSERT INTO assignment_history
            (assignment_id, from_status, to_status, changed_by, note, changed_at)
         VALUES (?, ?, 'completed', ?, 'Intento enviado', ?)",
    )
    .bind(assignment_id)
    .bind(&context.status)
    .bind(user.id)
    .bind(&now)
    .execute(&mut *transaction)
    .await?;

    transaction.commit().await?;

    Ok(Json(SubmitResult {
        assignment_id,
        status: "completed".to_string(),
        submitted_at: now,
    }))
}

async fn touch_response(
    transaction: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    response_id: i64,
    now: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE responses SET updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(response_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

async fn ensure_writable(
    pool: &SqlitePool,
    context: &AssignmentContext,
    now: &str,
) -> Result<(), ApiError> {
    if context.status == "completed" {
        return Err(ApiError::Conflict(
            "La asignación ya fue enviada y no admite cambios".to_string(),
        ));
    }
    if context.status == "expired" {
        return Err(ApiError::Conflict(
            "La asignación venció y no admite cambios".to_string(),
        ));
    }
    if is_past_deadline(context, now) {
        mark_expired(pool, context, now).await;
        return Err(ApiError::Conflict(
            "El plazo de la encuesta terminó; no se aceptan cambios".to_string(),
        ));
    }
    if now < context.start_at.as_str() {
        return Err(ApiError::Conflict(
            "La encuesta aún no inicia; intente más tarde".to_string(),
        ));
    }
    Ok(())
}

async fn mark_expired(pool: &SqlitePool, context: &AssignmentContext, now: &str) {
    if !matches!(context.status.as_str(), "pending" | "in_progress") {
        return;
    }
    let result = sqlx::query(
        "UPDATE survey_assignments
         SET status = 'expired', expired_at = ?
         WHERE id = ? AND status IN ('pending', 'in_progress')",
    )
    .bind(now)
    .bind(context.id)
    .execute(pool)
    .await;
    match result {
        Ok(done) if done.rows_affected() > 0 => {
            if let Err(error) = sqlx::query(
                "INSERT INTO assignment_history
                    (assignment_id, from_status, to_status, changed_by, note, changed_at)
                 VALUES (?, ?, 'expired', NULL, 'Vencimiento detectado por el servidor', ?)",
            )
            .bind(context.id)
            .bind(&context.status)
            .bind(now)
            .execute(pool)
            .await
            {
                tracing::error!(%error, "no se pudo registrar el vencimiento");
            }
        }
        Ok(_) => {}
        Err(error) => tracing::error!(%error, "no se pudo marcar la asignación vencida"),
    }
}

fn ensure_owner(context: &AssignmentContext, user: &AuthUser) -> Result<(), ApiError> {
    if context.respondent_id == user.id {
        Ok(())
    } else {
        Err(ApiError::Forbidden("No tiene acceso a esta asignación"))
    }
}

fn is_past_deadline(context: &AssignmentContext, now: &str) -> bool {
    context.survey_status != "published"
        || context.closed_at.is_some()
        || context.end_at.as_str() <= now
}

fn effective_status(stored: &str, context: &AssignmentContext, now: &str) -> &'static str {
    match stored {
        "completed" => "completed",
        "expired" => "expired",
        _ if is_past_deadline(context, now) => "expired",
        "pending" => "pending",
        _ => "in_progress",
    }
}

fn can_answer(context: &AssignmentContext, status: &str, now: &str) -> bool {
    matches!(status, "pending" | "in_progress")
        && context.survey_status == "published"
        && context.closed_at.is_none()
        && now >= context.start_at.as_str()
        && now < context.end_at.as_str()
}

async fn load_context(
    pool: &SqlitePool,
    id: i64,
) -> Result<Option<AssignmentContext>, sqlx::Error> {
    sqlx::query_as::<_, AssignmentContext>(
        "SELECT a.id, a.survey_version_id, v.version_number, a.respondent_id,
                a.attempt_number, a.status, a.assigned_at, a.started_at,
                a.completed_at, a.expired_at,
                s.id AS survey_id, s.title, s.description,
                s.status AS survey_status, s.start_at, s.end_at, s.closed_at
         FROM survey_assignments a
         JOIN surveys s ON s.id = a.survey_id
         JOIN survey_versions v ON v.id = a.survey_version_id
         WHERE a.id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

async fn load_answers(
    pool: &SqlitePool,
    response_id: i64,
) -> Result<HashMap<i64, (Option<String>, Vec<i64>)>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (i64, i64, Option<String>, Option<i64>)>(
        "SELECT a.id, a.question_id, a.value_text, o.option_id
         FROM response_answers a
         LEFT JOIN response_answer_options o ON o.answer_id = a.id
         WHERE a.response_id = ?
         ORDER BY a.question_id, o.option_id",
    )
    .bind(response_id)
    .fetch_all(pool)
    .await?;

    let mut answers: HashMap<i64, (Option<String>, Vec<i64>)> = HashMap::new();
    for (_, question_id, value_text, option_id) in rows {
        let entry = answers
            .entry(question_id)
            .or_insert((value_text, Vec::new()));
        if let Some(option_id) = option_id {
            entry.1.push(option_id);
        }
    }
    Ok(answers)
}

async fn load_questions(
    pool: &SqlitePool,
    context: &AssignmentContext,
) -> Result<Vec<QuestionWithAnswer>, sqlx::Error> {
    let question_rows = sqlx::query_as::<_, (i64, i64, String, String, Option<String>, bool)>(
        "SELECT id, position, kind, prompt, help_text, is_required
         FROM questions
         WHERE survey_version_id = ?
         ORDER BY position",
    )
    .bind(context.survey_version_id)
    .fetch_all(pool)
    .await?;

    let option_rows = sqlx::query_as::<_, (i64, i64, i64, String)>(
        "SELECT o.id, o.question_id, o.position, o.label
         FROM question_options o
         JOIN questions q ON q.id = o.question_id
         WHERE q.survey_version_id = ?
         ORDER BY o.question_id, o.position",
    )
    .bind(context.survey_version_id)
    .fetch_all(pool)
    .await?;

    let response: Option<(i64, String)> =
        sqlx::query_as("SELECT id, status FROM responses WHERE assignment_id = ?")
            .bind(context.id)
            .fetch_optional(pool)
            .await?;

    let mut answers: HashMap<i64, AnswerDto> = HashMap::new();
    if let Some((response_id, _)) = &response {
        let answer_rows = sqlx::query_as::<_, (i64, Option<String>, String)>(
            "SELECT question_id, value_text, updated_at
             FROM response_answers WHERE response_id = ?",
        )
        .bind(response_id)
        .fetch_all(pool)
        .await?;
        for (question_id, value_text, saved_at) in answer_rows {
            answers.insert(
                question_id,
                AnswerDto {
                    value_text,
                    option_ids: Vec::new(),
                    saved_at,
                },
            );
        }

        let option_rows = sqlx::query_as::<_, (i64, i64)>(
            "SELECT a.question_id, o.option_id
             FROM response_answer_options o
             JOIN response_answers a ON a.id = o.answer_id
             WHERE a.response_id = ?
             ORDER BY o.option_id",
        )
        .bind(response_id)
        .fetch_all(pool)
        .await?;
        for (question_id, option_id) in option_rows {
            if let Some(answer) = answers.get_mut(&question_id) {
                answer.option_ids.push(option_id);
            }
        }
    }

    let mut options: HashMap<i64, Vec<OptionRef>> = HashMap::new();
    for (id, question_id, position, label) in option_rows {
        options.entry(question_id).or_default().push(OptionRef {
            id,
            position,
            label,
        });
    }

    Ok(question_rows
        .into_iter()
        .map(
            |(id, position, kind, prompt, help_text, is_required)| QuestionWithAnswer {
                id,
                position,
                kind,
                prompt,
                help_text,
                is_required,
                options: options.remove(&id).unwrap_or_default(),
                answer: answers.remove(&id),
            },
        )
        .collect())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::{
        Router,
        body::Body,
        http::{HeaderMap, Request, StatusCode},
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

    const OPEN_START: &str = "2020-01-01T00:00:00.000Z";
    const OPEN_END: &str = "2099-12-31T23:59:59.000Z";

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

        for (id, username, role) in [
            (1, "admin", "administrator"),
            (2, "reg", "registrar"),
            (4, "resp1", "respondent"),
            (5, "resp2", "respondent"),
        ] {
            sqlx::query(
                "INSERT INTO users (id, username, display_name, password_hash)
                 VALUES (?, ?, ?, 'x')",
            )
            .bind(id)
            .bind(username)
            .bind(username)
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
        for (id, token) in [(4, "resp1-token"), (5, "resp2-token")] {
            sqlx::query(
                "INSERT INTO user_sessions (token_hash, user_id, expires_at)
                 VALUES (?, ?, '2099-01-01T00:00:00.000Z')",
            )
            .bind(auth::hash_token(token))
            .bind(id)
            .execute(&pool)
            .await
            .unwrap();
        }

        seed_survey(&pool, 1, OPEN_START, OPEN_END, false, true).await;
        seed_survey(
            &pool,
            2,
            "2099-01-01T00:00:00.000Z",
            "2100-01-01T00:00:00.000Z",
            false,
            false,
        )
        .await;
        seed_survey(
            &pool,
            3,
            "2019-01-01T00:00:00.000Z",
            "2019-12-31T23:59:59.000Z",
            false,
            false,
        )
        .await;
        seed_survey(&pool, 4, OPEN_START, OPEN_END, true, false).await;

        for (id, survey_id, respondent_id) in
            [(1, 1, 4), (2, 1, 5), (3, 2, 4), (4, 3, 4), (5, 4, 4)]
        {
            sqlx::query(
                "INSERT INTO survey_assignments
                    (id, survey_id, survey_version_id, respondent_id, assigned_by,
                     attempt_number, status, assigned_at)
                 VALUES (?, ?, ?, ?, 1, 1, 'pending', '2026-01-01T00:00:00.000Z')",
            )
            .bind(id)
            .bind(survey_id)
            .bind(survey_id)
            .bind(respondent_id)
            .execute(&pool)
            .await
            .unwrap();
        }

        AppState {
            pool,
            limiter: Arc::new(LoginLimiter::default()),
        }
    }

    async fn seed_survey(
        pool: &sqlx::SqlitePool,
        id: i64,
        start_at: &str,
        end_at: &str,
        closed: bool,
        with_questions: bool,
    ) {
        sqlx::query(
            "INSERT INTO surveys (id, created_by, title, status, start_at, end_at)
             VALUES (?, 1, ?, 'draft', ?, ?)",
        )
        .bind(id)
        .bind(format!("Encuesta {id}"))
        .bind(start_at)
        .bind(end_at)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO survey_versions
                (id, survey_id, version_number, status, title, created_by)
             VALUES (?, ?, 1, 'draft', ?, 1)",
        )
        .bind(id)
        .bind(id)
        .bind(format!("Encuesta {id}"))
        .execute(pool)
        .await
        .unwrap();

        if with_questions {
            for (question_id, position, kind, prompt, is_required) in [
                (1, 1, "single_choice", "Elige una", true),
                (2, 2, "multiple_choice", "Elige varias", false),
                (3, 3, "short_text", "Texto corto", true),
                (4, 4, "long_text", "Texto largo", false),
            ] {
                sqlx::query(
                    "INSERT INTO questions
                        (id, survey_version_id, position, kind, prompt, is_required)
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(question_id)
                .bind(id)
                .bind(position)
                .bind(kind)
                .bind(prompt)
                .bind(is_required)
                .execute(pool)
                .await
                .unwrap();
            }
            for (option_id, question_id, position, label) in [
                (1, 1, 1, "A"),
                (2, 1, 2, "B"),
                (3, 2, 1, "C"),
                (4, 2, 2, "D"),
                (5, 2, 3, "E"),
            ] {
                sqlx::query(
                    "INSERT INTO question_options (id, question_id, position, label)
                     VALUES (?, ?, ?, ?)",
                )
                .bind(option_id)
                .bind(question_id)
                .bind(position)
                .bind(label)
                .execute(pool)
                .await
                .unwrap();
            }
        }

        sqlx::query(
            "UPDATE survey_versions
             SET status = 'published', published_at = '2020-01-01T00:00:00.000Z'
             WHERE id = ?",
        )
        .bind(id)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "UPDATE surveys SET status = ?, current_version_id = ?, closed_at = ?
             WHERE id = ?",
        )
        .bind(if closed { "closed" } else { "published" })
        .bind(id)
        .bind(closed.then_some("2020-06-01T00:00:00.000Z"))
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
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

    async fn save(
        app: &Router,
        token: &str,
        assignment_id: i64,
        question_id: i64,
        body: Value,
    ) -> (StatusCode, Value) {
        send(
            app,
            request(
                "PUT",
                &format!("/api/my/assignments/{assignment_id}/answers/{question_id}"),
                Some(token),
                Some(body),
            ),
        )
        .await
    }

    async fn submit(app: &Router, token: &str, assignment_id: i64) -> (StatusCode, Value) {
        send(
            app,
            request(
                "POST",
                &format!("/api/my/assignments/{assignment_id}/submit"),
                Some(token),
                None,
            ),
        )
        .await
    }

    fn question(detail: &Value, id: i64) -> &Value {
        detail["questions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|question| question["id"] == id)
            .unwrap()
    }

    #[tokio::test]
    async fn respondent_lists_only_own_assignments() {
        let app = build_router(test_state().await);

        let (status, own) = send(
            &app,
            request("GET", "/api/my/assignments", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let mut ids = own
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        assert_eq!(ids, vec![1, 3, 4, 5]);

        let (status, other) = send(
            &app,
            request("GET", "/api/my/assignments", Some("resp2-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(other.as_array().unwrap().len(), 1);
        assert_eq!(other[0]["id"], 2);
    }

    #[tokio::test]
    async fn detail_returns_questions_and_reflects_saved_answers() {
        let app = build_router(test_state().await);

        let (status, detail) = send(
            &app,
            request("GET", "/api/my/assignments/1", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["status"], "pending");
        assert_eq!(detail["can_answer"], true);
        assert_eq!(detail["questions"].as_array().unwrap().len(), 4);
        assert_eq!(question(&detail, 1)["options"].as_array().unwrap().len(), 2);
        assert!(question(&detail, 1)["answer"].is_null());

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "option_ids": [1] })).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = save(&app, "resp1-token", 1, 3, json!({ "value_text": "Hola" })).await;
        assert_eq!(status, StatusCode::OK);

        let (_, detail) = send(
            &app,
            request("GET", "/api/my/assignments/1", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(detail["status"], "in_progress");
        assert_eq!(question(&detail, 1)["answer"]["option_ids"], json!([1]));
        assert_eq!(question(&detail, 3)["answer"]["value_text"], "Hola");
        assert!(question(&detail, 1)["answer"]["saved_at"].is_string());
    }

    #[tokio::test]
    async fn answer_validation_rejects_wrong_type_or_foreign_options() {
        let app = build_router(test_state().await);

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "option_ids": [1, 2] })).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "single_choice con dos opciones"
        );

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "option_ids": [3] })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "opción de otra pregunta");

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "value_text": "x" })).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "texto en pregunta de opción"
        );

        let (status, _) = save(&app, "resp1-token", 1, 3, json!({ "option_ids": [1] })).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "opción en pregunta de texto"
        );

        let (status, _) = save(
            &app,
            "resp1-token",
            1,
            3,
            json!({ "value_text": "x".repeat(MAX_SHORT_TEXT + 1) }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "texto demasiado largo");

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "option_ids": [] })).await;
        assert_eq!(status, StatusCode::OK, "vaciar una respuesta es válido");

        let (status, _) = save(&app, "resp1-token", 1, 3, json!({ "value_text": "   " })).await;
        assert_eq!(status, StatusCode::OK, "texto vacío equivale a limpiar");
    }

    #[tokio::test]
    async fn autosave_is_idempotent_and_promotes_assignment_once() {
        let state = test_state().await;
        let app = build_router(state.clone());

        for _ in 0..2 {
            let (status, body) =
                save(&app, "resp1-token", 1, 3, json!({ "value_text": "Hola" })).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["status"], "in_progress");
        }

        let answers: i64 =
            sqlx::query_scalar("SELECT count(*) FROM response_answers WHERE question_id = 3")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(answers, 1);

        let responses: i64 = sqlx::query_scalar("SELECT count(*) FROM responses")
            .fetch_one(&state.pool)
            .await
            .unwrap();
        assert_eq!(responses, 1);

        let status: String =
            sqlx::query_scalar("SELECT status FROM survey_assignments WHERE id = 1")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(status, "in_progress");

        let promotions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM assignment_history
             WHERE assignment_id = 1 AND to_status = 'in_progress'",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(promotions, 1);
    }

    #[tokio::test]
    async fn windows_are_enforced_and_expiration_is_persisted() {
        let state = test_state().await;
        let app = build_router(state.clone());

        let (status, body) = save(&app, "resp1-token", 3, 1, json!({ "option_ids": [1] })).await;
        assert_eq!(status, StatusCode::CONFLICT, "encuesta futura: {body}");

        let (status, body) = save(&app, "resp1-token", 4, 1, json!({ "option_ids": [1] })).await;
        assert_eq!(status, StatusCode::CONFLICT, "encuesta vencida: {body}");
        let status_db: String =
            sqlx::query_scalar("SELECT status FROM survey_assignments WHERE id = 4")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(status_db, "expired");
        let expired_history: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM assignment_history
             WHERE assignment_id = 4 AND to_status = 'expired'",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(expired_history, 1);

        let (status, _) = save(&app, "resp1-token", 5, 1, json!({ "option_ids": [1] })).await;
        assert_eq!(status, StatusCode::CONFLICT, "encuesta cerrada");
        let (status, _) = submit(&app, "resp1-token", 5).await;
        assert_eq!(status, StatusCode::CONFLICT, "cerrada no se puede enviar");

        let (_, detail) = send(
            &app,
            request("GET", "/api/my/assignments/4", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(detail["status"], "expired");
        assert_eq!(detail["can_answer"], false);

        let (_, future) = send(
            &app,
            request("GET", "/api/my/assignments/3", Some("resp1-token"), None),
        )
        .await;
        assert_eq!(future["can_answer"], false);
    }

    #[tokio::test]
    async fn submit_requires_required_answers_then_completes_the_attempt() {
        let state = test_state().await;
        let app = build_router(state.clone());

        let (status, _) = save(&app, "resp1-token", 1, 1, json!({ "option_ids": [1] })).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = submit(&app, "resp1-token", 1).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

        let (status, _) = save(&app, "resp1-token", 1, 3, json!({ "value_text": "Ok" })).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = submit(&app, "resp1-token", 1).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "completed");

        let (assignment_status, response_status): (String, String) = sqlx::query_as(
            "SELECT a.status, r.status
             FROM survey_assignments a JOIN responses r ON r.assignment_id = a.id
             WHERE a.id = 1",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(assignment_status, "completed");
        assert_eq!(response_status, "completed");

        let submitted_at: Option<String> =
            sqlx::query_scalar("SELECT submitted_at FROM responses WHERE assignment_id = 1")
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert!(submitted_at.is_some());

        let (status, _) = save(&app, "resp1-token", 1, 3, json!({ "value_text": "Cambio" })).await;
        assert_eq!(status, StatusCode::CONFLICT, "completada es inmutable");

        let (status, _) = submit(&app, "resp1-token", 1).await;
        assert_eq!(status, StatusCode::CONFLICT, "no se envía dos veces");
    }

    #[tokio::test]
    async fn respondent_cannot_read_or_write_another_respondents_attempt() {
        let app = build_router(test_state().await);

        let (status, _) = send(
            &app,
            request("GET", "/api/my/assignments/1", Some("resp2-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = save(&app, "resp2-token", 1, 3, json!({ "value_text": "x" })).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = submit(&app, "resp2-token", 1).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn my_assignment_list_paginates_and_reports_total() {
        let app = build_router(test_state().await);
        let (status, headers, page) = send_with_headers(
            &app,
            request(
                "GET",
                "/api/my/assignments?limit=2&offset=1",
                Some("resp1-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["x-total-count"], "4");
        let ids = page
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![4, 3], "orden descendente por id, offset 1");
    }
}
