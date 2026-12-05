use std::collections::HashMap;

use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::audit;
use crate::auth::{self, AuthUser, Role};
use crate::error::ApiError;
use crate::routes::{page_headers, resolve_page};
use crate::state::AppState;

const MAX_QUESTIONS: usize = 100;
const MAX_OPTIONS: usize = 50;

#[derive(Deserialize)]
pub struct ListSurveysQuery {
    limit: Option<i64>,
    offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct SurveyInput {
    title: String,
    description: Option<String>,
    start_at: String,
    end_at: String,
    #[serde(default)]
    questions: Vec<QuestionInput>,
}

#[derive(Deserialize)]
pub struct QuestionInput {
    kind: QuestionKind,
    prompt: String,
    help_text: Option<String>,
    #[serde(default)]
    is_required: bool,
    #[serde(default)]
    options: Vec<OptionInput>,
}

#[derive(Deserialize)]
pub struct OptionInput {
    label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum QuestionKind {
    SingleChoice,
    MultipleChoice,
    ShortText,
    LongText,
}

impl QuestionKind {
    fn as_code(self) -> &'static str {
        match self {
            Self::SingleChoice => "single_choice",
            Self::MultipleChoice => "multiple_choice",
            Self::ShortText => "short_text",
            Self::LongText => "long_text",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        match code {
            "single_choice" => Some(Self::SingleChoice),
            "multiple_choice" => Some(Self::MultipleChoice),
            "short_text" => Some(Self::ShortText),
            "long_text" => Some(Self::LongText),
            _ => None,
        }
    }

    fn is_choice(self) -> bool {
        matches!(self, Self::SingleChoice | Self::MultipleChoice)
    }
}

#[derive(Clone, PartialEq)]
struct NormalizedContent {
    title: String,
    description: Option<String>,
    questions: Vec<NormalizedQuestion>,
}

#[derive(Clone, PartialEq)]
struct NormalizedQuestion {
    kind: QuestionKind,
    prompt: String,
    help_text: Option<String>,
    is_required: bool,
    options: Vec<String>,
}

struct NormalizedSurvey {
    content: NormalizedContent,
    start_at: String,
    end_at: String,
}

#[derive(Serialize)]
pub struct UserRef {
    id: i64,
    username: String,
    display_name: String,
}

#[derive(Serialize)]
pub struct OptionDto {
    id: i64,
    position: i64,
    label: String,
}

#[derive(Serialize)]
pub struct QuestionDto {
    id: i64,
    position: i64,
    kind: String,
    prompt: String,
    help_text: Option<String>,
    is_required: bool,
    options: Vec<OptionDto>,
}

#[derive(Serialize)]
pub struct VersionDto {
    id: i64,
    version_number: i64,
    status: String,
    title: String,
    description: Option<String>,
    published_at: Option<String>,
    created_at: String,
    questions: Vec<QuestionDto>,
}

#[derive(Serialize)]
pub struct SurveyDetail {
    id: i64,
    title: String,
    description: Option<String>,
    status: String,
    start_at: String,
    end_at: String,
    created_at: String,
    updated_at: String,
    published_at: Option<String>,
    closed_at: Option<String>,
    created_by: UserRef,
    current_version: Option<VersionDto>,
    draft_version: Option<VersionDto>,
}

#[derive(Serialize)]
pub struct SurveySummary {
    id: i64,
    title: String,
    status: String,
    start_at: String,
    end_at: String,
    created_at: String,
    updated_at: String,
    created_by: UserRef,
    current_version_number: Option<i64>,
    has_draft: bool,
}

#[derive(sqlx::FromRow)]
struct SurveyRow {
    id: i64,
    created_by: i64,
    title: String,
    description: Option<String>,
    status: String,
    current_version_id: Option<i64>,
    start_at: String,
    end_at: String,
    published_at: Option<String>,
    closed_at: Option<String>,
    created_at: String,
    updated_at: String,
    creator_username: String,
    creator_display_name: String,
    creator_is_admin: bool,
}

#[derive(sqlx::FromRow)]
struct SummaryRow {
    id: i64,
    title: String,
    status: String,
    start_at: String,
    end_at: String,
    created_at: String,
    updated_at: String,
    created_by: i64,
    creator_username: String,
    creator_display_name: String,
    current_version_number: Option<i64>,
    has_draft: bool,
}

pub async fn list(
    State(state): State<AppState>,
    user: AuthUser,
    Query(page): Query<ListSurveysQuery>,
) -> Result<(HeaderMap, Json<Vec<SurveySummary>>), ApiError> {
    user.require_password_changed()?;
    ensure_author(&user)?;

    let (limit, offset) = resolve_page(page.limit, page.offset)?;
    let (rows, total) = if user.has_role(Role::Administrator) {
        let rows = sqlx::query_as::<_, SummaryRow>(
            "SELECT s.id, s.title, s.status, s.start_at, s.end_at, s.created_at, s.updated_at,
                    s.created_by,
                    u.username AS creator_username, u.display_name AS creator_display_name,
                    v.version_number AS current_version_number,
                    EXISTS(
                        SELECT 1 FROM survey_versions d
                        WHERE d.survey_id = s.id AND d.status = 'draft'
                    ) AS has_draft
             FROM surveys s
             JOIN users u ON u.id = s.created_by
             LEFT JOIN survey_versions v ON v.id = s.current_version_id
             ORDER BY s.updated_at DESC, s.id DESC
             LIMIT ? OFFSET ?",
        )
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;
        let total = sqlx::query_scalar("SELECT count(*) FROM surveys")
            .fetch_one(&state.pool)
            .await?;
        (rows, total)
    } else {
        let rows = sqlx::query_as::<_, SummaryRow>(
            "SELECT s.id, s.title, s.status, s.start_at, s.end_at, s.created_at, s.updated_at,
                    s.created_by,
                    u.username AS creator_username, u.display_name AS creator_display_name,
                    v.version_number AS current_version_number,
                    EXISTS(
                        SELECT 1 FROM survey_versions d
                        WHERE d.survey_id = s.id AND d.status = 'draft'
                    ) AS has_draft
             FROM surveys s
             JOIN users u ON u.id = s.created_by
             LEFT JOIN survey_versions v ON v.id = s.current_version_id
             WHERE s.created_by = ?
                OR EXISTS(
                    SELECT 1
                    FROM user_roles ur
                    JOIN roles r ON r.id = ur.role_id
                    WHERE ur.user_id = s.created_by AND r.code = 'administrator'
                )
             ORDER BY s.updated_at DESC, s.id DESC
             LIMIT ? OFFSET ?",
        )
        .bind(user.id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&state.pool)
        .await?;
        let total = sqlx::query_scalar(
            "SELECT count(*) FROM surveys s
             WHERE s.created_by = ?
                OR EXISTS(
                    SELECT 1
                    FROM user_roles ur
                    JOIN roles r ON r.id = ur.role_id
                    WHERE ur.user_id = s.created_by AND r.code = 'administrator'
                )",
        )
        .bind(user.id)
        .fetch_one(&state.pool)
        .await?;
        (rows, total)
    };

    Ok((
        page_headers(total),
        Json(
            rows.into_iter()
                .map(|row| SurveySummary {
                    id: row.id,
                    title: row.title,
                    status: row.status,
                    start_at: row.start_at,
                    end_at: row.end_at,
                    created_at: row.created_at,
                    updated_at: row.updated_at,
                    created_by: UserRef {
                        id: row.created_by,
                        username: row.creator_username,
                        display_name: row.creator_display_name,
                    },
                    current_version_number: row.current_version_number,
                    has_draft: row.has_draft,
                })
                .collect(),
        ),
    ))
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(input): Json<SurveyInput>,
) -> Result<(StatusCode, Json<SurveyDetail>), ApiError> {
    user.require_password_changed()?;
    ensure_author(&user)?;

    let survey = normalize(input)?;
    let now = auth::now_timestamp();

    let mut transaction = state.pool.begin().await?;
    let result = sqlx::query(
        "INSERT INTO surveys
            (created_by, title, description, status, start_at, end_at, created_at, updated_at)
         VALUES (?, ?, ?, 'draft', ?, ?, ?, ?)",
    )
    .bind(user.id)
    .bind(&survey.content.title)
    .bind(&survey.content.description)
    .bind(&survey.start_at)
    .bind(&survey.end_at)
    .bind(&now)
    .bind(&now)
    .execute(&mut *transaction)
    .await?;
    let survey_id = result.last_insert_rowid();

    let version_id = insert_version(
        &mut transaction,
        survey_id,
        1,
        &survey.content,
        user.id,
        &now,
    )
    .await?;
    insert_questions(&mut transaction, version_id, &survey.content.questions).await?;
    transaction.commit().await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "survey.create",
        "survey",
        Some(survey_id),
        json!({ "title": survey.content.title }),
    )
    .await;

    let row = load_survey(&state.pool, survey_id)
        .await?
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("la encuesta creada no existe")))?;
    Ok((
        StatusCode::CREATED,
        Json(load_detail(&state.pool, &row).await?),
    ))
}

pub async fn detail(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<SurveyDetail>, ApiError> {
    user.require_password_changed()?;
    let row = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    ensure_can_view(&user, &row)?;
    Ok(Json(load_detail(&state.pool, &row).await?))
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
    Json(input): Json<SurveyInput>,
) -> Result<Json<SurveyDetail>, ApiError> {
    user.require_password_changed()?;
    let survey = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    ensure_can_manage(&user, &survey)?;

    if survey.status == "closed" {
        return Err(ApiError::Conflict(
            "La encuesta está cerrada y no admite cambios".to_string(),
        ));
    }
    let now = auth::now_timestamp();
    if survey.end_at <= now {
        return Err(ApiError::Conflict(
            "El plazo de la encuesta terminó y no admite cambios".to_string(),
        ));
    }

    let normalized = normalize(input)?;

    let draft: Option<(i64, i64)> = sqlx::query_as(
        "SELECT id, version_number FROM survey_versions
         WHERE survey_id = ? AND status = 'draft'",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;

    let unchanged = match (&draft, survey.current_version_id) {
        (None, Some(version_id)) => load_version(&state.pool, version_id)
            .await?
            .is_some_and(|version| normalized_from(&version) == normalized.content),
        _ => false,
    };

    let mut transaction = state.pool.begin().await?;
    let mut draft_version_number = None;

    if let Some((version_id, version_number)) = draft {
        sqlx::query("UPDATE survey_versions SET title = ?, description = ? WHERE id = ?")
            .bind(&normalized.content.title)
            .bind(&normalized.content.description)
            .bind(version_id)
            .execute(&mut *transaction)
            .await?;
        sqlx::query("DELETE FROM questions WHERE survey_version_id = ?")
            .bind(version_id)
            .execute(&mut *transaction)
            .await?;
        insert_questions(&mut transaction, version_id, &normalized.content.questions).await?;
        draft_version_number = Some(version_number);
    } else if !unchanged {
        let next_number: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version_number), 0) + 1
             FROM survey_versions WHERE survey_id = ?",
        )
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
        let version_id = insert_version(
            &mut transaction,
            id,
            next_number,
            &normalized.content,
            user.id,
            &now,
        )
        .await?;
        insert_questions(&mut transaction, version_id, &normalized.content.questions).await?;
        draft_version_number = Some(next_number);
    }

    sqlx::query(
        "UPDATE surveys
         SET title = ?, description = ?, start_at = ?, end_at = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(&normalized.content.title)
    .bind(&normalized.content.description)
    .bind(&normalized.start_at)
    .bind(&normalized.end_at)
    .bind(&now)
    .bind(id)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "survey.update",
        "survey",
        Some(id),
        json!({
            "content_changed": draft_version_number.is_some(),
            "draft_version": draft_version_number
        }),
    )
    .await;

    let row = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    Ok(Json(load_detail(&state.pool, &row).await?))
}

pub async fn publish(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<SurveyDetail>, ApiError> {
    user.require_password_changed()?;
    let survey = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    ensure_can_manage(&user, &survey)?;

    if survey.status == "closed" {
        return Err(ApiError::Conflict("La encuesta está cerrada".to_string()));
    }
    let now = auth::now_timestamp();
    if survey.end_at <= now {
        return Err(ApiError::Conflict(
            "No se puede publicar una encuesta cuyo plazo ya terminó".to_string(),
        ));
    }

    let draft: Option<(i64, i64)> = sqlx::query_as(
        "SELECT id, version_number FROM survey_versions
         WHERE survey_id = ? AND status = 'draft'",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((version_id, version_number)) = draft else {
        return Err(ApiError::Conflict(
            "No hay una versión en borrador para publicar".to_string(),
        ));
    };

    let question_count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM questions WHERE survey_version_id = ?")
            .bind(version_id)
            .fetch_one(&state.pool)
            .await?;
    if question_count == 0 {
        return Err(ApiError::BadRequest(
            "La versión debe tener al menos una pregunta".to_string(),
        ));
    }

    let mut transaction = state.pool.begin().await?;
    sqlx::query("UPDATE survey_versions SET status = 'published', published_at = ? WHERE id = ?")
        .bind(&now)
        .bind(version_id)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "UPDATE surveys
         SET status = 'published', current_version_id = ?,
             published_at = COALESCE(published_at, ?), updated_at = ?
         WHERE id = ?",
    )
    .bind(version_id)
    .bind(&now)
    .bind(&now)
    .bind(id)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "survey.publish",
        "survey",
        Some(id),
        json!({ "version": version_number }),
    )
    .await;

    let row = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    Ok(Json(load_detail(&state.pool, &row).await?))
}

pub async fn close(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<i64>,
) -> Result<Json<SurveyDetail>, ApiError> {
    user.require_password_changed()?;
    let survey = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    ensure_can_manage(&user, &survey)?;

    if survey.status != "published" {
        return Err(ApiError::Conflict(
            "Solo se puede cerrar una encuesta publicada".to_string(),
        ));
    }

    let now = auth::now_timestamp();
    sqlx::query("UPDATE surveys SET status = 'closed', closed_at = ?, updated_at = ? WHERE id = ?")
        .bind(&now)
        .bind(&now)
        .bind(id)
        .execute(&state.pool)
        .await?;

    audit::record(
        &state.pool,
        Some(user.id),
        "survey.close",
        "survey",
        Some(id),
        json!({}),
    )
    .await;

    let row = load_survey(&state.pool, id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    Ok(Json(load_detail(&state.pool, &row).await?))
}

fn ensure_author(user: &AuthUser) -> Result<(), ApiError> {
    if user.has_role(Role::Administrator) || user.has_role(Role::Registrar) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "No tiene permiso para administrar encuestas",
        ))
    }
}

fn ensure_can_view(user: &AuthUser, survey: &SurveyRow) -> Result<(), ApiError> {
    if user.has_role(Role::Administrator) || survey.created_by == user.id || survey.creator_is_admin
    {
        Ok(())
    } else {
        Err(ApiError::Forbidden("No tiene acceso a esta encuesta"))
    }
}

fn ensure_can_manage(user: &AuthUser, survey: &SurveyRow) -> Result<(), ApiError> {
    if user.has_role(Role::Administrator) || survey.created_by == user.id {
        Ok(())
    } else {
        Err(ApiError::Forbidden(
            "Solo el administrador o el creador puede modificar esta encuesta",
        ))
    }
}

async fn load_survey(pool: &SqlitePool, id: i64) -> Result<Option<SurveyRow>, sqlx::Error> {
    sqlx::query_as::<_, SurveyRow>(
        "SELECT s.id, s.created_by, s.title, s.description, s.status, s.current_version_id,
                s.start_at, s.end_at, s.published_at, s.closed_at, s.created_at, s.updated_at,
                u.username AS creator_username, u.display_name AS creator_display_name,
                EXISTS(
                    SELECT 1
                    FROM user_roles ur
                    JOIN roles r ON r.id = ur.role_id
                    WHERE ur.user_id = s.created_by AND r.code = 'administrator'
                ) AS creator_is_admin
         FROM surveys s
         JOIN users u ON u.id = s.created_by
         WHERE s.id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

async fn load_detail(pool: &SqlitePool, survey: &SurveyRow) -> Result<SurveyDetail, sqlx::Error> {
    let current_version = match survey.current_version_id {
        Some(version_id) => load_version(pool, version_id).await?,
        None => None,
    };
    let draft_id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM survey_versions WHERE survey_id = ? AND status = 'draft'",
    )
    .bind(survey.id)
    .fetch_optional(pool)
    .await?;
    let draft_version = match draft_id {
        Some(version_id) => load_version(pool, version_id).await?,
        None => None,
    };

    Ok(SurveyDetail {
        id: survey.id,
        title: survey.title.clone(),
        description: survey.description.clone(),
        status: survey.status.clone(),
        start_at: survey.start_at.clone(),
        end_at: survey.end_at.clone(),
        created_at: survey.created_at.clone(),
        updated_at: survey.updated_at.clone(),
        published_at: survey.published_at.clone(),
        closed_at: survey.closed_at.clone(),
        created_by: UserRef {
            id: survey.created_by,
            username: survey.creator_username.clone(),
            display_name: survey.creator_display_name.clone(),
        },
        current_version,
        draft_version,
    })
}

async fn load_version(
    pool: &SqlitePool,
    version_id: i64,
) -> Result<Option<VersionDto>, sqlx::Error> {
    let row = sqlx::query_as::<
        _,
        (
            i64,
            i64,
            String,
            String,
            Option<String>,
            Option<String>,
            String,
        ),
    >(
        "SELECT id, version_number, status, title, description, published_at, created_at
         FROM survey_versions WHERE id = ?",
    )
    .bind(version_id)
    .fetch_optional(pool)
    .await?;
    let Some((id, version_number, status, title, description, published_at, created_at)) = row
    else {
        return Ok(None);
    };

    Ok(Some(VersionDto {
        id,
        version_number,
        status,
        title,
        description,
        published_at,
        created_at,
        questions: load_questions(pool, version_id).await?,
    }))
}

async fn load_questions(
    pool: &SqlitePool,
    version_id: i64,
) -> Result<Vec<QuestionDto>, sqlx::Error> {
    let rows = sqlx::query_as::<_, (i64, i64, String, String, Option<String>, bool)>(
        "SELECT id, position, kind, prompt, help_text, is_required
         FROM questions WHERE survey_version_id = ? ORDER BY position",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;

    let option_rows = sqlx::query_as::<_, (i64, i64, i64, String)>(
        "SELECT o.id, o.question_id, o.position, o.label
         FROM question_options o
         JOIN questions q ON q.id = o.question_id
         WHERE q.survey_version_id = ?
         ORDER BY o.question_id, o.position",
    )
    .bind(version_id)
    .fetch_all(pool)
    .await?;

    let mut options: HashMap<i64, Vec<OptionDto>> = HashMap::new();
    for (id, question_id, position, label) in option_rows {
        options.entry(question_id).or_default().push(OptionDto {
            id,
            position,
            label,
        });
    }

    Ok(rows
        .into_iter()
        .map(
            |(id, position, kind, prompt, help_text, is_required)| QuestionDto {
                id,
                position,
                kind,
                prompt,
                help_text,
                is_required,
                options: options.remove(&id).unwrap_or_default(),
            },
        )
        .collect())
}

fn normalized_from(version: &VersionDto) -> NormalizedContent {
    NormalizedContent {
        title: version.title.clone(),
        description: version.description.clone(),
        questions: version
            .questions
            .iter()
            .map(|question| NormalizedQuestion {
                kind: QuestionKind::from_code(&question.kind).unwrap_or(QuestionKind::ShortText),
                prompt: question.prompt.clone(),
                help_text: question.help_text.clone(),
                is_required: question.is_required,
                options: question
                    .options
                    .iter()
                    .map(|option| option.label.clone())
                    .collect(),
            })
            .collect(),
    }
}

async fn insert_version(
    transaction: &mut Transaction<'_, Sqlite>,
    survey_id: i64,
    version_number: i64,
    content: &NormalizedContent,
    user_id: i64,
    now: &str,
) -> Result<i64, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO survey_versions
            (survey_id, version_number, status, title, description, created_by, created_at)
         VALUES (?, ?, 'draft', ?, ?, ?, ?)",
    )
    .bind(survey_id)
    .bind(version_number)
    .bind(&content.title)
    .bind(&content.description)
    .bind(user_id)
    .bind(now)
    .execute(&mut **transaction)
    .await?;
    Ok(result.last_insert_rowid())
}

async fn insert_questions(
    transaction: &mut Transaction<'_, Sqlite>,
    version_id: i64,
    questions: &[NormalizedQuestion],
) -> Result<(), sqlx::Error> {
    for (index, question) in questions.iter().enumerate() {
        let result = sqlx::query(
            "INSERT INTO questions
                (survey_version_id, position, kind, prompt, help_text, is_required)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(version_id)
        .bind((index + 1) as i64)
        .bind(question.kind.as_code())
        .bind(&question.prompt)
        .bind(&question.help_text)
        .bind(question.is_required)
        .execute(&mut **transaction)
        .await?;
        let question_id = result.last_insert_rowid();

        for (option_index, label) in question.options.iter().enumerate() {
            sqlx::query(
                "INSERT INTO question_options (question_id, position, label) VALUES (?, ?, ?)",
            )
            .bind(question_id)
            .bind((option_index + 1) as i64)
            .bind(label)
            .execute(&mut **transaction)
            .await?;
        }
    }
    Ok(())
}

fn normalize(input: SurveyInput) -> Result<NormalizedSurvey, ApiError> {
    let title = input.title.trim().to_string();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::BadRequest(
            "El título debe tener entre 1 y 200 caracteres".to_string(),
        ));
    }

    let description = input
        .description
        .map(|description| description.trim().to_string())
        .filter(|description| !description.is_empty());
    if description
        .as_ref()
        .is_some_and(|description| description.chars().count() > 5000)
    {
        return Err(ApiError::BadRequest(
            "La descripción no puede superar 5000 caracteres".to_string(),
        ));
    }

    let start = parse_timestamp(&input.start_at)?;
    let end = parse_timestamp(&input.end_at)?;
    if end <= start {
        return Err(ApiError::BadRequest(
            "La fecha de fin debe ser posterior a la de inicio".to_string(),
        ));
    }

    if input.questions.len() > MAX_QUESTIONS {
        return Err(ApiError::BadRequest(format!(
            "La encuesta no puede tener más de {MAX_QUESTIONS} preguntas"
        )));
    }

    let questions = input
        .questions
        .into_iter()
        .enumerate()
        .map(|(index, question)| normalize_question(question, index))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(NormalizedSurvey {
        content: NormalizedContent {
            title,
            description,
            questions,
        },
        start_at: auth::timestamp(start),
        end_at: auth::timestamp(end),
    })
}

fn normalize_question(
    question: QuestionInput,
    index: usize,
) -> Result<NormalizedQuestion, ApiError> {
    let number = index + 1;

    let prompt = question.prompt.trim().to_string();
    if prompt.is_empty() || prompt.chars().count() > 2000 {
        return Err(ApiError::BadRequest(format!(
            "La pregunta {number} debe tener entre 1 y 2000 caracteres"
        )));
    }

    let help_text = question
        .help_text
        .map(|help| help.trim().to_string())
        .filter(|help| !help.is_empty());
    if help_text
        .as_ref()
        .is_some_and(|help| help.chars().count() > 2000)
    {
        return Err(ApiError::BadRequest(format!(
            "La ayuda de la pregunta {number} no puede superar 2000 caracteres"
        )));
    }

    let mut options = Vec::with_capacity(question.options.len());
    for option in question.options {
        let label = option.label.trim().to_string();
        if label.is_empty() || label.chars().count() > 500 {
            return Err(ApiError::BadRequest(format!(
                "Cada opción de la pregunta {number} debe tener entre 1 y 500 caracteres"
            )));
        }
        options.push(label);
    }

    if question.kind.is_choice() {
        if !(2..=MAX_OPTIONS).contains(&options.len()) {
            return Err(ApiError::BadRequest(format!(
                "La pregunta {number} debe tener entre 2 y {MAX_OPTIONS} opciones"
            )));
        }
    } else if !options.is_empty() {
        return Err(ApiError::BadRequest(format!(
            "La pregunta {number} es de texto y no admite opciones"
        )));
    }

    Ok(NormalizedQuestion {
        kind: question.kind,
        prompt,
        help_text,
        is_required: question.is_required,
        options,
    })
}

fn parse_timestamp(value: &str) -> Result<DateTime<Utc>, ApiError> {
    DateTime::parse_from_rfc3339(value.trim())
        .map(|moment| moment.with_timezone(&Utc))
        .map_err(|_| {
            ApiError::BadRequest(format!(
                "Fecha inválida: '{value}'. Use formato RFC 3339, por ejemplo 2027-01-31T18:00:00Z"
            ))
        })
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

    const START: &str = "2027-01-01T00:00:00Z";
    const END: &str = "2027-12-31T23:59:59Z";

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
            (2, "reg_a", "registrar"),
            (3, "reg_b", "registrar"),
            (4, "resp", "respondent"),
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

        for (id, token) in [
            (1, "admin-token"),
            (2, "reg-a-token"),
            (3, "reg-b-token"),
            (4, "resp-token"),
        ] {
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

        AppState {
            pool,
            limiter: Arc::new(LoginLimiter::default()),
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

    fn payload(title: &str, prompt: &str, start: &str, end: &str) -> Value {
        json!({
            "title": title,
            "description": null,
            "start_at": start,
            "end_at": end,
            "questions": [{
                "kind": "single_choice",
                "prompt": prompt,
                "help_text": null,
                "is_required": true,
                "options": [{ "label": "Sí" }, { "label": "No" }]
            }]
        })
    }

    async fn create_survey(app: &Router, token: &str, title: &str, prompt: &str) -> i64 {
        let (status, body) = send(
            app,
            request(
                "POST",
                "/api/surveys",
                Some(token),
                Some(payload(title, prompt, START, END)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body["id"].as_i64().unwrap()
    }

    fn ids(value: &Value) -> Vec<i64> {
        let mut ids = value
            .as_array()
            .unwrap()
            .iter()
            .map(|survey| survey["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids
    }

    #[tokio::test]
    async fn registrar_visibility_is_limited_to_admin_and_own_surveys() {
        let app = build_router(test_state().await);
        let admin_survey = create_survey(&app, "admin-token", "Del admin", "P1").await;
        let reg_a_survey = create_survey(&app, "reg-a-token", "De A", "P2").await;
        let reg_b_survey = create_survey(&app, "reg-b-token", "De B", "P3").await;

        let (status, body) = send(
            &app,
            request("GET", "/api/surveys", Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&body), vec![admin_survey, reg_a_survey]);

        let (status, body) = send(
            &app,
            request("GET", "/api/surveys", Some("reg-b-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&body), vec![admin_survey, reg_b_survey]);

        let (status, body) = send(
            &app,
            request("GET", "/api/surveys", Some("admin-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ids(&body), vec![admin_survey, reg_a_survey, reg_b_survey]);
    }

    #[tokio::test]
    async fn registrar_cannot_read_or_modify_another_registrars_survey() {
        let app = build_router(test_state().await);
        let survey_id = create_survey(&app, "reg-a-token", "De A", "P1").await;
        let uri = format!("/api/surveys/{survey_id}");

        let (status, _) = send(&app, request("GET", &uri, Some("reg-b-token"), None)).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = send(
            &app,
            request(
                "PUT",
                &uri,
                Some("reg-b-token"),
                Some(payload("Hack", "P", START, END)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-b-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = send(&app, request("GET", &uri, Some("reg-a-token"), None)).await;
        assert_eq!(status, StatusCode::OK);

        let (status, _) = send(&app, request("GET", &uri, Some("admin-token"), None)).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn editing_published_survey_creates_new_version_and_keeps_history() {
        let state = test_state().await;
        let app = build_router(state.clone());
        let survey_id = create_survey(&app, "reg-a-token", "Original", "Pregunta original").await;
        let uri = format!("/api/surveys/{survey_id}");

        let (status, body) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "published");
        assert_eq!(body["current_version"]["version_number"], 1);
        assert_eq!(body["draft_version"], Value::Null);

        let (status, body) = send(
            &app,
            request(
                "PUT",
                &uri,
                Some("reg-a-token"),
                Some(payload("Original", "Pregunta cambiada", START, END)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            body["current_version"]["questions"][0]["prompt"],
            "Pregunta original"
        );
        assert_eq!(body["draft_version"]["version_number"], 2);
        assert_eq!(
            body["draft_version"]["questions"][0]["prompt"],
            "Pregunta cambiada"
        );

        let version_one: i64 = sqlx::query_scalar(
            "SELECT id FROM survey_versions WHERE survey_id = ? AND version_number = 1",
        )
        .bind(survey_id)
        .fetch_one(&state.pool)
        .await
        .unwrap();
        let stored_prompt: String =
            sqlx::query_scalar("SELECT prompt FROM questions WHERE survey_version_id = ?")
                .bind(version_one)
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(stored_prompt, "Pregunta original");

        let (status, body) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["current_version"]["version_number"], 2);
        assert_eq!(body["draft_version"], Value::Null);

        let versions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM survey_versions WHERE survey_id = ?")
                .bind(survey_id)
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(versions, 2);
    }

    #[tokio::test]
    async fn schedule_only_update_does_not_create_a_version() {
        let state = test_state().await;
        let app = build_router(state.clone());
        let survey_id = create_survey(&app, "reg-a-token", "Horario", "P1").await;
        let uri = format!("/api/surveys/{survey_id}");

        let (status, _) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = send(
            &app,
            request(
                "PUT",
                &uri,
                Some("reg-a-token"),
                Some(payload("Horario", "P1", START, "2027-12-30T23:59:59Z")),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["draft_version"], Value::Null);
        assert_eq!(body["current_version"]["version_number"], 1);
        assert_eq!(body["end_at"], "2027-12-30T23:59:59.000Z");

        let versions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM survey_versions WHERE survey_id = ?")
                .bind(survey_id)
                .fetch_one(&state.pool)
                .await
                .unwrap();
        assert_eq!(versions, 1);
    }

    #[tokio::test]
    async fn publishing_requires_questions_and_an_open_window() {
        let app = build_router(test_state().await);

        let (status, body) = send(
            &app,
            request(
                "POST",
                "/api/surveys",
                Some("reg-a-token"),
                Some(json!({
                    "title": "Vacía",
                    "description": null,
                    "start_at": START,
                    "end_at": END,
                    "questions": []
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let empty_id = body["id"].as_i64().unwrap();

        let (status, body) = send(
            &app,
            request(
                "POST",
                &format!("/api/surveys/{empty_id}/publish"),
                Some("reg-a-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

        let (status, body) = send(
            &app,
            request(
                "POST",
                "/api/surveys",
                Some("reg-a-token"),
                Some(payload(
                    "Vencida",
                    "P1",
                    "2020-01-01T00:00:00Z",
                    "2020-12-31T00:00:00Z",
                )),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let expired_id = body["id"].as_i64().unwrap();

        let (status, body) = send(
            &app,
            request(
                "POST",
                &format!("/api/surveys/{expired_id}/publish"),
                Some("reg-a-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }

    #[tokio::test]
    async fn closed_survey_rejects_edits_and_publishing() {
        let app = build_router(test_state().await);
        let survey_id = create_survey(&app, "reg-a-token", "Cierre", "P1").await;
        let uri = format!("/api/surveys/{survey_id}");

        let (status, _) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = send(
            &app,
            request("POST", &format!("{uri}/close"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["status"], "closed");

        let (status, _) = send(
            &app,
            request(
                "PUT",
                &uri,
                Some("reg-a-token"),
                Some(payload("Cierre", "P2", START, END)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        let (status, _) = send(
            &app,
            request("POST", &format!("{uri}/publish"), Some("reg-a-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);
    }

    #[tokio::test]
    async fn validation_rejects_bad_schedule_and_single_option_choice() {
        let app = build_router(test_state().await);

        let (status, _) = send(
            &app,
            request(
                "POST",
                "/api/surveys",
                Some("reg-a-token"),
                Some(payload("Mala", "P1", END, START)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        let (status, _) = send(
            &app,
            request(
                "POST",
                "/api/surveys",
                Some("reg-a-token"),
                Some(json!({
                    "title": "Una opción",
                    "description": null,
                    "start_at": START,
                    "end_at": END,
                    "questions": [{
                        "kind": "single_choice",
                        "prompt": "¿Sí?",
                        "is_required": true,
                        "options": [{ "label": "Única" }]
                    }]
                })),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn respondent_cannot_list_or_manage_surveys() {
        let app = build_router(test_state().await);
        let (status, _) = send(
            &app,
            request("GET", "/api/surveys", Some("resp-token"), None),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        let (status, _) = send(
            &app,
            request(
                "POST",
                "/api/surveys",
                Some("resp-token"),
                Some(payload("No", "P", START, END)),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn survey_list_paginates_and_reports_visible_total() {
        let app = build_router(test_state().await);
        for title in ["A", "B", "C"] {
            create_survey(&app, "admin-token", title, "P").await;
        }

        let (status, headers, page) = send_with_headers(
            &app,
            request(
                "GET",
                "/api/surveys?limit=2&offset=2",
                Some("reg-a-token"),
                None,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["x-total-count"], "3");
        assert_eq!(page.as_array().unwrap().len(), 1);
        assert_eq!(page[0]["id"], 1, "orden descendente por id, offset 2");
    }
}
