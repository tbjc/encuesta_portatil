use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderValue, header},
    response::{IntoResponse, Response},
};
use rust_xlsxwriter::{Format, Workbook, Worksheet};
use serde::Serialize;
use sqlx::SqlitePool;

use crate::audit;
use crate::auth::{self, AuthUser, Role};
use crate::error::ApiError;
use crate::routes::PersonRef;
use crate::state::AppState;

const XLSX_MIME: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
const EXCEL_CELL_LIMIT: usize = 32_767;

#[derive(Clone, Copy)]
enum Scope {
    All,
    AssignedBy(i64),
}

impl Scope {
    fn code(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::AssignedBy(_) => "assigned_by_registrar",
        }
    }
}

#[derive(sqlx::FromRow)]
struct ReportSurvey {
    id: i64,
    title: String,
    description: Option<String>,
    status: String,
    start_at: String,
    end_at: String,
    closed_at: Option<String>,
    created_by: i64,
    current_version_id: Option<i64>,
    creator_is_admin: bool,
}

#[derive(sqlx::FromRow)]
struct AttemptRow {
    id: i64,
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
    response_id: Option<i64>,
    submitted_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: i64,
    version_number: i64,
    title: String,
    published_at: Option<String>,
}

#[derive(sqlx::FromRow)]
struct QuestionRow {
    id: i64,
    survey_version_id: i64,
    position: i64,
    kind: String,
    prompt: String,
    help_text: Option<String>,
    is_required: bool,
}

#[derive(sqlx::FromRow)]
struct OptionRow {
    id: i64,
    question_id: i64,
    position: i64,
    label: String,
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    response_id: i64,
    question_id: i64,
    value_text: Option<String>,
    saved_at: String,
}

#[derive(sqlx::FromRow)]
struct AnswerOptionRow {
    response_id: i64,
    question_id: i64,
    option_id: i64,
}

#[derive(sqlx::FromRow)]
struct HistoryRow {
    assignment_id: i64,
    from_status: Option<String>,
    to_status: String,
    changed_by_username: Option<String>,
    note: Option<String>,
    changed_at: String,
}

#[derive(Serialize)]
pub struct ResultsResponse {
    survey: SurveyMeta,
    server_time: String,
    scope: &'static str,
    counts: AttemptCounts,
    versions: Vec<VersionResults>,
    attempts: Vec<AttemptResult>,
}

#[derive(Serialize)]
struct SurveyMeta {
    id: i64,
    title: String,
    description: Option<String>,
    status: String,
    start_at: String,
    end_at: String,
    closed_at: Option<String>,
}

impl From<ReportSurvey> for SurveyMeta {
    fn from(survey: ReportSurvey) -> Self {
        Self {
            id: survey.id,
            title: survey.title,
            description: survey.description,
            status: survey.status,
            start_at: survey.start_at,
            end_at: survey.end_at,
            closed_at: survey.closed_at,
        }
    }
}

#[derive(Serialize, Default)]
struct AttemptCounts {
    total: i64,
    completed: i64,
    expired: i64,
    unanswered: i64,
}

#[derive(Serialize)]
struct VersionResults {
    id: i64,
    version_number: i64,
    title: String,
    published_at: Option<String>,
    questions: Vec<QuestionResult>,
}

#[derive(Serialize)]
struct QuestionResult {
    id: i64,
    position: i64,
    kind: String,
    prompt: String,
    help_text: Option<String>,
    is_required: bool,
    answered: i64,
    options: Vec<OptionResult>,
}

#[derive(Serialize)]
struct OptionResult {
    id: i64,
    position: i64,
    label: String,
    count: i64,
}

#[derive(Serialize)]
struct AttemptResult {
    id: i64,
    attempt_number: i64,
    version_id: i64,
    version_number: i64,
    respondent: PersonRef,
    assigned_by: PersonRef,
    status: String,
    report_status: &'static str,
    assigned_at: String,
    started_at: Option<String>,
    completed_at: Option<String>,
    expired_at: Option<String>,
    submitted_at: Option<String>,
    answers: Vec<AnswerResult>,
}

#[derive(Serialize)]
struct AnswerResult {
    question_id: i64,
    value_text: Option<String>,
    option_ids: Vec<i64>,
    saved_at: String,
}

struct ReportData {
    survey: ReportSurvey,
    scope: Scope,
    scope_label: String,
    server_time: String,
    counts: AttemptCounts,
    versions: Vec<VersionResults>,
    attempts: Vec<AttemptResult>,
    history: Vec<HistoryRow>,
}

pub async fn results(
    State(state): State<AppState>,
    user: AuthUser,
    Path(survey_id): Path<i64>,
) -> Result<Json<ResultsResponse>, ApiError> {
    user.require_password_changed()?;
    let data = build_report(&state.pool, &user, survey_id).await?;
    Ok(Json(ResultsResponse {
        survey: SurveyMeta::from(data.survey),
        server_time: data.server_time,
        scope: data.scope.code(),
        counts: data.counts,
        versions: data.versions,
        attempts: data.attempts,
    }))
}

pub async fn download(
    State(state): State<AppState>,
    user: AuthUser,
    Path(survey_id): Path<i64>,
) -> Result<Response, ApiError> {
    user.require_password_changed()?;
    let data = build_report(&state.pool, &user, survey_id).await?;
    let bytes = data.to_xlsx()?;

    audit::record(
        &state.pool,
        Some(user.id),
        "report.download",
        "survey",
        Some(survey_id),
        serde_json::json!({
            "format": "xlsx",
            "scope": data.scope.code(),
            "attempts": data.counts.total,
        }),
    )
    .await;

    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"encuesta-{survey_id}-resultados.xlsx\""
    ))
    .map_err(|error| ApiError::Internal(anyhow::anyhow!("cabecera inválida: {error}")))?;

    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(XLSX_MIME)),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        bytes,
    )
        .into_response())
}

async fn build_report(
    pool: &SqlitePool,
    user: &AuthUser,
    survey_id: i64,
) -> Result<ReportData, ApiError> {
    let survey = load_survey(pool, survey_id)
        .await?
        .ok_or(ApiError::NotFound("Encuesta no encontrada"))?;
    let scope = authorize(user, &survey)?;
    let now = auth::now_timestamp();
    ensure_finished(&survey, &now)?;

    let attempt_rows = load_attempts(pool, survey_id, scope).await?;
    let answers = load_answers(pool, survey_id, scope).await?;

    let mut version_ids: BTreeSet<i64> = attempt_rows
        .iter()
        .map(|attempt| attempt.survey_version_id)
        .collect();
    if version_ids.is_empty() {
        if let Some(current) = survey.current_version_id {
            version_ids.insert(current);
        }
    }

    let versions = load_versions(pool, survey_id, &version_ids).await?;
    let mut versions = build_versions(pool, survey_id, &version_ids, versions).await?;

    let mut counts = AttemptCounts::default();
    for attempt in &attempt_rows {
        counts.total += 1;
        match report_status(attempt) {
            "completed" => counts.completed += 1,
            "expired" => counts.expired += 1,
            _ => counts.unanswered += 1,
        }
    }

    // Distribución por pregunta; solo cuentan intentos del ámbito autorizado.
    for attempt in &attempt_rows {
        let Some(response_id) = attempt.response_id else {
            continue;
        };
        let Some(attempt_answers) = answers.get(&response_id) else {
            continue;
        };
        let Some(version) = versions
            .iter_mut()
            .find(|version| version.id == attempt.survey_version_id)
        else {
            continue;
        };
        for question in &mut version.questions {
            let Some(answer) = attempt_answers.get(&question.id) else {
                continue;
            };
            if !has_content(&question.kind, answer) {
                continue;
            }
            question.answered += 1;
            for option in &mut question.options {
                if answer.option_ids.contains(&option.id) {
                    option.count += 1;
                }
            }
        }
    }

    let mut answers = answers;
    let attempts = attempt_rows
        .into_iter()
        .map(|row| {
            let mut answers = row
                .response_id
                .and_then(|response_id| answers.remove(&response_id))
                .map(|answers| answers.into_values().collect::<Vec<_>>())
                .unwrap_or_default();
            answers.sort_by_key(|answer| answer.question_id);
            let label = report_status(&row);
            AttemptResult {
                id: row.id,
                attempt_number: row.attempt_number,
                version_id: row.survey_version_id,
                version_number: row.version_number,
                respondent: PersonRef {
                    id: row.respondent_id,
                    username: row.respondent_username,
                    display_name: row.respondent_display_name,
                },
                assigned_by: PersonRef {
                    id: row.assigned_by_id,
                    username: row.assigned_by_username,
                    display_name: row.assigned_by_display_name,
                },
                status: row.status,
                report_status: label,
                assigned_at: row.assigned_at,
                started_at: row.started_at,
                completed_at: row.completed_at,
                expired_at: row.expired_at,
                submitted_at: row.submitted_at,
                answers,
            }
        })
        .collect();

    let history = load_history(pool, survey_id, scope).await?;

    let scope_label = match scope {
        Scope::All => "Todos los intentos".to_string(),
        Scope::AssignedBy(_) => format!("Solo intentos asignados por {}", user.display_name),
    };

    Ok(ReportData {
        survey,
        scope,
        scope_label,
        server_time: now,
        counts,
        versions,
        attempts,
        history,
    })
}

fn authorize(user: &AuthUser, survey: &ReportSurvey) -> Result<Scope, ApiError> {
    if user.has_role(Role::Administrator) {
        return Ok(Scope::All);
    }
    if user.has_role(Role::Registrar) && (survey.created_by == user.id || survey.creator_is_admin) {
        return Ok(Scope::AssignedBy(user.id));
    }
    Err(ApiError::Forbidden(
        "No tiene acceso a los resultados de esta encuesta",
    ))
}

fn ensure_finished(survey: &ReportSurvey, now: &str) -> Result<(), ApiError> {
    let finished = survey.status == "closed"
        || (survey.status == "published" && now >= survey.end_at.as_str());
    if finished {
        Ok(())
    } else {
        Err(ApiError::Conflict(
            "Los resultados estarán disponibles cuando la encuesta termine".to_string(),
        ))
    }
}

fn report_status(attempt: &AttemptRow) -> &'static str {
    if attempt.status == "completed" {
        "completed"
    } else if attempt.response_id.is_some() {
        "expired"
    } else {
        "unanswered"
    }
}

fn report_label(status: &str) -> &'static str {
    match status {
        "completed" => "Completada",
        "expired" => "Vencida",
        _ => "Sin responder",
    }
}

fn has_content(kind: &str, answer: &AnswerResult) -> bool {
    if matches!(kind, "short_text" | "long_text") {
        answer
            .value_text
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty())
    } else {
        !answer.option_ids.is_empty()
    }
}

async fn load_survey(
    pool: &SqlitePool,
    survey_id: i64,
) -> Result<Option<ReportSurvey>, sqlx::Error> {
    sqlx::query_as::<_, ReportSurvey>(
        "SELECT s.id, s.title, s.description, s.status, s.start_at, s.end_at,
                s.closed_at, s.created_by, s.current_version_id,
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

async fn load_attempts(
    pool: &SqlitePool,
    survey_id: i64,
    scope: Scope,
) -> Result<Vec<AttemptRow>, sqlx::Error> {
    let mut sql = String::from(
        "SELECT a.id, a.survey_version_id, v.version_number, a.respondent_id,
                r.username AS respondent_username,
                r.display_name AS respondent_display_name,
                ab.id AS assigned_by_id, ab.username AS assigned_by_username,
                ab.display_name AS assigned_by_display_name,
                a.attempt_number, a.status, a.assigned_at, a.started_at,
                a.completed_at, a.expired_at,
                resp.id AS response_id, resp.submitted_at
         FROM survey_assignments a
         JOIN survey_versions v ON v.id = a.survey_version_id
         JOIN users r ON r.id = a.respondent_id
         JOIN users ab ON ab.id = a.assigned_by
         LEFT JOIN responses resp ON resp.assignment_id = a.id
         WHERE a.survey_id = ?",
    );
    if matches!(scope, Scope::AssignedBy(_)) {
        sql.push_str(" AND a.assigned_by = ?");
    }
    sql.push_str(" ORDER BY a.id");

    let mut query = sqlx::query_as::<_, AttemptRow>(&sql).bind(survey_id);
    if let Scope::AssignedBy(user_id) = scope {
        query = query.bind(user_id);
    }
    query.fetch_all(pool).await
}

async fn load_answers(
    pool: &SqlitePool,
    survey_id: i64,
    scope: Scope,
) -> Result<HashMap<i64, BTreeMap<i64, AnswerResult>>, sqlx::Error> {
    let mut text_sql = String::from(
        "SELECT ra.response_id, ra.question_id, ra.value_text, ra.updated_at AS saved_at
         FROM response_answers ra
         JOIN responses resp ON resp.id = ra.response_id
         JOIN survey_assignments a ON a.id = resp.assignment_id
         WHERE a.survey_id = ?",
    );
    if matches!(scope, Scope::AssignedBy(_)) {
        text_sql.push_str(" AND a.assigned_by = ?");
    }
    text_sql.push_str(" ORDER BY ra.response_id, ra.question_id");

    let mut text_query = sqlx::query_as::<_, AnswerRow>(&text_sql).bind(survey_id);
    if let Scope::AssignedBy(user_id) = scope {
        text_query = text_query.bind(user_id);
    }
    let text_rows = text_query.fetch_all(pool).await?;

    let mut options_sql = String::from(
        "SELECT ra.response_id, ra.question_id, rao.option_id
         FROM response_answer_options rao
         JOIN response_answers ra ON ra.id = rao.answer_id
         JOIN responses resp ON resp.id = ra.response_id
         JOIN survey_assignments a ON a.id = resp.assignment_id
         WHERE a.survey_id = ?",
    );
    if matches!(scope, Scope::AssignedBy(_)) {
        options_sql.push_str(" AND a.assigned_by = ?");
    }
    options_sql.push_str(" ORDER BY ra.response_id, ra.question_id, rao.option_id");

    let mut options_query = sqlx::query_as::<_, AnswerOptionRow>(&options_sql).bind(survey_id);
    if let Scope::AssignedBy(user_id) = scope {
        options_query = options_query.bind(user_id);
    }
    let option_rows = options_query.fetch_all(pool).await?;

    let mut answers: HashMap<i64, BTreeMap<i64, AnswerResult>> = HashMap::new();
    for row in text_rows {
        answers.entry(row.response_id).or_default().insert(
            row.question_id,
            AnswerResult {
                question_id: row.question_id,
                value_text: row.value_text,
                option_ids: Vec::new(),
                saved_at: row.saved_at,
            },
        );
    }
    for row in option_rows {
        if let Some(answer) = answers
            .get_mut(&row.response_id)
            .and_then(|questions| questions.get_mut(&row.question_id))
        {
            answer.option_ids.push(row.option_id);
        }
    }
    Ok(answers)
}

async fn load_versions(
    pool: &SqlitePool,
    survey_id: i64,
    version_ids: &BTreeSet<i64>,
) -> Result<Vec<VersionRow>, sqlx::Error> {
    let rows = sqlx::query_as::<_, VersionRow>(
        "SELECT id, version_number, title, published_at
         FROM survey_versions
         WHERE survey_id = ? AND status = 'published'
         ORDER BY version_number",
    )
    .bind(survey_id)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|version| version_ids.contains(&version.id))
        .collect())
}

async fn build_versions(
    pool: &SqlitePool,
    survey_id: i64,
    version_ids: &BTreeSet<i64>,
    rows: Vec<VersionRow>,
) -> Result<Vec<VersionResults>, sqlx::Error> {
    let mut versions = rows
        .into_iter()
        .map(|row| VersionResults {
            id: row.id,
            version_number: row.version_number,
            title: row.title,
            published_at: row.published_at,
            questions: Vec::new(),
        })
        .collect::<Vec<_>>();

    let question_rows = sqlx::query_as::<_, QuestionRow>(
        "SELECT q.id, q.survey_version_id, q.position, q.kind, q.prompt,
                q.help_text, q.is_required
         FROM questions q
         JOIN survey_versions v ON v.id = q.survey_version_id
         WHERE v.survey_id = ? AND v.status = 'published'
         ORDER BY q.survey_version_id, q.position",
    )
    .bind(survey_id)
    .fetch_all(pool)
    .await?;
    for row in question_rows {
        if !version_ids.contains(&row.survey_version_id) {
            continue;
        }
        if let Some(version) = versions
            .iter_mut()
            .find(|version| version.id == row.survey_version_id)
        {
            version.questions.push(QuestionResult {
                id: row.id,
                position: row.position,
                kind: row.kind,
                prompt: row.prompt,
                help_text: row.help_text,
                is_required: row.is_required,
                answered: 0,
                options: Vec::new(),
            });
        }
    }

    let option_rows = sqlx::query_as::<_, OptionRow>(
        "SELECT o.id, o.question_id, o.position, o.label
         FROM question_options o
         JOIN questions q ON q.id = o.question_id
         JOIN survey_versions v ON v.id = q.survey_version_id
         WHERE v.survey_id = ? AND v.status = 'published'
         ORDER BY o.question_id, o.position",
    )
    .bind(survey_id)
    .fetch_all(pool)
    .await?;
    for row in option_rows {
        if let Some(question) = versions
            .iter_mut()
            .flat_map(|version| &mut version.questions)
            .find(|question| question.id == row.question_id)
        {
            question.options.push(OptionResult {
                id: row.id,
                position: row.position,
                label: row.label,
                count: 0,
            });
        }
    }

    Ok(versions)
}

async fn load_history(
    pool: &SqlitePool,
    survey_id: i64,
    scope: Scope,
) -> Result<Vec<HistoryRow>, sqlx::Error> {
    let mut sql = String::from(
        "SELECT h.assignment_id, h.from_status, h.to_status,
                u.username AS changed_by_username, h.note, h.changed_at
         FROM assignment_history h
         JOIN survey_assignments a ON a.id = h.assignment_id
         LEFT JOIN users u ON u.id = h.changed_by
         WHERE a.survey_id = ?",
    );
    if matches!(scope, Scope::AssignedBy(_)) {
        sql.push_str(" AND a.assigned_by = ?");
    }
    sql.push_str(" ORDER BY h.assignment_id, h.id");

    let mut query = sqlx::query_as::<_, HistoryRow>(&sql).bind(survey_id);
    if let Scope::AssignedBy(user_id) = scope {
        query = query.bind(user_id);
    }
    query.fetch_all(pool).await
}

impl ReportData {
    fn to_xlsx(&self) -> Result<Vec<u8>, ApiError> {
        let mut workbook = Workbook::new();
        self.write_summary(&mut workbook)?;
        self.write_answers(&mut workbook)?;
        self.write_history(&mut workbook)?;
        workbook
            .save_to_buffer()
            .map_err(|error| ApiError::Internal(anyhow::anyhow!("xlsx: {error}")))
    }

    fn write_summary(&self, workbook: &mut Workbook) -> Result<(), ApiError> {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Resumen").map_err(xlsx_error)?;
        let bold = Format::new().set_bold();

        let mut row = 0u32;
        write_pair(sheet, &mut row, "Encuesta", &self.survey.title, &bold)?;
        if let Some(description) = &self.survey.description {
            write_pair(sheet, &mut row, "Descripción", description, &bold)?;
        }
        write_pair(sheet, &mut row, "Estado", &self.survey.status, &bold)?;
        write_pair(
            sheet,
            &mut row,
            "Inicio (UTC)",
            &self.survey.start_at,
            &bold,
        )?;
        write_pair(sheet, &mut row, "Fin (UTC)", &self.survey.end_at, &bold)?;
        write_pair(
            sheet,
            &mut row,
            "Cierre (UTC)",
            self.survey.closed_at.as_deref().unwrap_or("—"),
            &bold,
        )?;
        write_pair(sheet, &mut row, "Generado (UTC)", &self.server_time, &bold)?;
        write_pair(sheet, &mut row, "Alcance", &self.scope_label, &bold)?;

        row += 1;
        write_pair(
            sheet,
            &mut row,
            "Intentos",
            &self.counts.total.to_string(),
            &bold,
        )?;
        write_pair(
            sheet,
            &mut row,
            "Completadas",
            &self.counts.completed.to_string(),
            &bold,
        )?;
        write_pair(
            sheet,
            &mut row,
            "Vencidas con respuestas parciales",
            &self.counts.expired.to_string(),
            &bold,
        )?;
        write_pair(
            sheet,
            &mut row,
            "Sin responder",
            &self.counts.unanswered.to_string(),
            &bold,
        )?;

        row += 1;
        for version in &self.versions {
            sheet
                .write_string_with_format(
                    row,
                    0,
                    format!("Versión {}", version.version_number),
                    &bold,
                )
                .map_err(xlsx_error)?;
            row += 1;
            for question in &version.questions {
                sheet
                    .write_string_with_format(row, 0, safe_cell(&question.prompt), &bold)
                    .map_err(xlsx_error)?;
                row += 1;
                if matches!(question.kind.as_str(), "single_choice" | "multiple_choice") {
                    for option in &question.options {
                        write_pair(
                            sheet,
                            &mut row,
                            &format!("  {}", option.label),
                            &option.count.to_string(),
                            &bold,
                        )?;
                    }
                } else {
                    write_pair(
                        sheet,
                        &mut row,
                        "  Respuestas de texto",
                        &question.answered.to_string(),
                        &bold,
                    )?;
                }
            }
            row += 1;
        }

        sheet.set_column_width(0, 48).map_err(xlsx_error)?;
        sheet.set_column_width(1, 60).map_err(xlsx_error)?;
        Ok(())
    }

    fn write_answers(&self, workbook: &mut Workbook) -> Result<(), ApiError> {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Respuestas").map_err(xlsx_error)?;
        let bold = Format::new().set_bold();

        let base_headers = [
            "Intento",
            "Versión",
            "Respondedor",
            "Usuario",
            "Asignado por",
            "Estado",
            "Asignado (UTC)",
            "Iniciado (UTC)",
            "Enviado (UTC)",
            "Vencido (UTC)",
        ];
        let mut column = 0u16;
        for header in base_headers {
            sheet
                .write_string_with_format(0, column, header, &bold)
                .map_err(xlsx_error)?;
            column += 1;
        }

        // Una columna por pregunta de cada versión usada por los intentos.
        let mut columns: Vec<(i64, i64)> = Vec::new();
        for version in &self.versions {
            for question in &version.questions {
                let label = if self.versions.len() > 1 {
                    format!("v{} · {}", version.version_number, question.prompt)
                } else {
                    question.prompt.clone()
                };
                sheet
                    .write_string_with_format(0, column, safe_cell(&label), &bold)
                    .map_err(xlsx_error)?;
                columns.push((version.id, question.id));
                column += 1;
            }
        }

        for (index, attempt) in self.attempts.iter().enumerate() {
            let row = index as u32 + 1;
            sheet
                .write_number(row, 0, attempt.attempt_number as f64)
                .map_err(xlsx_error)?;
            sheet
                .write_number(row, 1, attempt.version_number as f64)
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 2, safe_cell(&attempt.respondent.display_name))
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 3, safe_cell(&attempt.respondent.username))
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 4, safe_cell(&attempt.assigned_by.display_name))
                .map_err(xlsx_error)?;
            sheet
                .write_string(row, 5, report_label(attempt.report_status))
                .map_err(xlsx_error)?;
            for (offset, value) in [
                attempt.assigned_at.as_str(),
                attempt.started_at.as_deref().unwrap_or(""),
                attempt.submitted_at.as_deref().unwrap_or(""),
                attempt.expired_at.as_deref().unwrap_or(""),
            ]
            .into_iter()
            .enumerate()
            {
                sheet
                    .write_string(row, 6 + offset as u16, safe_cell(value))
                    .map_err(xlsx_error)?;
            }

            for (offset, (version_id, question_id)) in columns.iter().enumerate() {
                if *version_id != attempt.version_id {
                    continue;
                }
                if let Some(answer) = attempt
                    .answers
                    .iter()
                    .find(|answer| answer.question_id == *question_id)
                {
                    let value = self.answer_display(attempt.version_id, *question_id, answer);
                    sheet
                        .write_string(row, 10 + offset as u16, safe_cell(&value))
                        .map_err(xlsx_error)?;
                }
            }
        }

        sheet.set_column_width(0, 10).map_err(xlsx_error)?;
        sheet.set_column_width(1, 10).map_err(xlsx_error)?;
        for column in 2..5 {
            sheet.set_column_width(column, 24).map_err(xlsx_error)?;
        }
        sheet.set_column_width(5, 16).map_err(xlsx_error)?;
        for column in 6..10 {
            sheet.set_column_width(column, 22).map_err(xlsx_error)?;
        }
        for column in 10..10 + columns.len() as u16 {
            sheet.set_column_width(column, 36).map_err(xlsx_error)?;
        }
        Ok(())
    }

    fn write_history(&self, workbook: &mut Workbook) -> Result<(), ApiError> {
        let sheet = workbook.add_worksheet();
        sheet.set_name("Intentos").map_err(xlsx_error)?;
        let bold = Format::new().set_bold();

        let headers = ["Intento", "Desde", "Hacia", "Actor", "Nota", "Fecha (UTC)"];
        for (column, header) in headers.iter().enumerate() {
            sheet
                .write_string_with_format(0, column as u16, *header, &bold)
                .map_err(xlsx_error)?;
        }
        for (index, row) in self.history.iter().enumerate() {
            let line = index as u32 + 1;
            sheet
                .write_number(line, 0, row.assignment_id as f64)
                .map_err(xlsx_error)?;
            sheet
                .write_string(
                    line,
                    1,
                    safe_cell(row.from_status.as_deref().unwrap_or("—")),
                )
                .map_err(xlsx_error)?;
            sheet
                .write_string(line, 2, safe_cell(&row.to_status))
                .map_err(xlsx_error)?;
            sheet
                .write_string(
                    line,
                    3,
                    safe_cell(row.changed_by_username.as_deref().unwrap_or("sistema")),
                )
                .map_err(xlsx_error)?;
            sheet
                .write_string(line, 4, safe_cell(row.note.as_deref().unwrap_or("")))
                .map_err(xlsx_error)?;
            sheet
                .write_string(line, 5, safe_cell(&row.changed_at))
                .map_err(xlsx_error)?;
        }

        sheet.set_column_width(0, 10).map_err(xlsx_error)?;
        sheet.set_column_width(1, 14).map_err(xlsx_error)?;
        sheet.set_column_width(2, 14).map_err(xlsx_error)?;
        sheet.set_column_width(3, 18).map_err(xlsx_error)?;
        sheet.set_column_width(4, 48).map_err(xlsx_error)?;
        sheet.set_column_width(5, 24).map_err(xlsx_error)?;
        Ok(())
    }

    fn answer_display(&self, version_id: i64, question_id: i64, answer: &AnswerResult) -> String {
        let Some(question) = self
            .versions
            .iter()
            .find(|version| version.id == version_id)
            .and_then(|version| {
                version
                    .questions
                    .iter()
                    .find(|question| question.id == question_id)
            })
        else {
            return String::new();
        };
        if matches!(question.kind.as_str(), "short_text" | "long_text") {
            answer.value_text.clone().unwrap_or_default()
        } else {
            question
                .options
                .iter()
                .filter(|option| answer.option_ids.contains(&option.id))
                .map(|option| option.label.clone())
                .collect::<Vec<_>>()
                .join("; ")
        }
    }
}

fn write_pair(
    sheet: &mut Worksheet,
    row: &mut u32,
    label: &str,
    value: &str,
    bold: &Format,
) -> Result<(), ApiError> {
    sheet
        .write_string_with_format(*row, 0, safe_cell(label), bold)
        .map_err(xlsx_error)?;
    sheet
        .write_string(*row, 1, safe_cell(value))
        .map_err(xlsx_error)?;
    *row += 1;
    Ok(())
}

fn xlsx_error(error: rust_xlsxwriter::XlsxError) -> ApiError {
    ApiError::Internal(anyhow::anyhow!("xlsx: {error}"))
}

/// Neutraliza fórmulas y trunca al límite visible de Excel.
fn safe_cell(value: &str) -> String {
    let mut text: String = value.chars().take(EXCEL_CELL_LIMIT - 1).collect();
    if value.chars().count() >= EXCEL_CELL_LIMIT {
        text.push('…');
    }
    let first = text.trim_start().chars().next();
    let dangerous =
        matches!(first, Some('=' | '+' | '-' | '@')) || text.starts_with(['\t', '\r', '\n']);
    if dangerous { format!("'{text}") } else { text }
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
    use serde_json::Value;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use tower::ServiceExt;

    use super::*;
    use crate::auth::limiter::LoginLimiter;
    use crate::db;
    use crate::routes::build_router;
    use crate::state::AppState;

    const PAST_START: &str = "2019-01-01T00:00:00.000Z";
    const PAST_END: &str = "2019-12-31T23:59:59.000Z";
    const FUTURE_START: &str = "2020-01-01T00:00:00.000Z";
    const FUTURE_END: &str = "2099-12-31T23:59:59.000Z";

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
            (4, "resp1", "respondent"),
            (5, "resp2", "respondent"),
            (6, "resp3", "respondent"),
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
            (4, "resp1-token"),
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

        // Encuesta 1: del admin, cerrada manualmente, con intentos.
        seed_survey(
            &pool,
            1,
            1,
            "closed",
            Some("2019-06-01T00:00:00.000Z"),
            true,
        )
        .await;
        // Encuesta 2: de reg_a, aún abierta.
        seed_survey(&pool, 2, 2, "published", None, true).await;
        // Encuesta 3: del admin, terminada por reloj, sin intentos.
        seed_survey(&pool, 3, 1, "published", None, true).await;
        sqlx::query("UPDATE surveys SET start_at = ?, end_at = ? WHERE id = 3")
            .bind(PAST_START)
            .bind(PAST_END)
            .execute(&pool)
            .await
            .unwrap();
        // Encuesta 4: de reg_b, cerrada; invisible para reg_a.
        seed_survey(
            &pool,
            4,
            3,
            "closed",
            Some("2019-06-01T00:00:00.000Z"),
            true,
        )
        .await;

        sqlx::query(
            "INSERT INTO survey_assignments
                (id, survey_id, survey_version_id, respondent_id, assigned_by,
                 attempt_number, status, assigned_at, started_at, completed_at)
             VALUES
                (1, 1, 1, 4, 2, 1, 'completed', ?, ?, ?),
                (2, 1, 1, 5, 3, 1, 'completed', ?, ?, ?),
                (3, 1, 1, 6, 2, 1, 'expired', ?, ?, NULL)",
        )
        .bind(PAST_START)
        .bind(PAST_START)
        .bind("2019-06-02T00:00:00.000Z")
        .bind(PAST_START)
        .bind(PAST_START)
        .bind("2019-06-02T00:00:00.000Z")
        .bind(PAST_START)
        .bind(PAST_START)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO responses
                (id, assignment_id, survey_version_id, status, created_at, updated_at, submitted_at)
             VALUES
                (1, 1, 1, 'in_progress', ?, ?, ?),
                (2, 2, 1, 'in_progress', ?, ?, ?),
                (3, 3, 1, 'in_progress', ?, ?, NULL)",
        )
        .bind(PAST_START)
        .bind(PAST_START)
        .bind("2019-06-02T00:00:00.000Z")
        .bind(PAST_START)
        .bind(PAST_START)
        .bind("2019-06-02T00:00:00.000Z")
        .bind(PAST_START)
        .bind(PAST_START)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO response_answers
                (id, response_id, survey_version_id, question_id, value_text, updated_at)
             VALUES
                (1, 1, 1, 11, NULL, ?),
                (2, 1, 1, 12, 'Hola', ?),
                (3, 2, 1, 11, NULL, ?),
                (4, 3, 1, 11, NULL, ?)",
        )
        .bind(PAST_START)
        .bind(PAST_START)
        .bind(PAST_START)
        .bind(PAST_START)
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO response_answer_options (answer_id, question_id, option_id)
             VALUES (1, 11, 11), (3, 11, 12), (4, 11, 11)",
        )
        .execute(&pool)
        .await
        .unwrap();

        sqlx::query("UPDATE responses SET status = 'completed' WHERE id IN (1, 2)")
            .execute(&pool)
            .await
            .unwrap();

        for (assignment_id, from_status, to_status) in [
            (1, "pending", "in_progress"),
            (1, "in_progress", "completed"),
            (2, "pending", "completed"),
            (3, "pending", "expired"),
        ] {
            sqlx::query(
                "INSERT INTO assignment_history
                    (assignment_id, from_status, to_status, changed_by, note, changed_at)
                 VALUES (?, ?, ?, NULL, NULL, ?)",
            )
            .bind(assignment_id)
            .bind(from_status)
            .bind(to_status)
            .bind(PAST_START)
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
        created_by: i64,
        status: &str,
        closed_at: Option<&str>,
        with_questions: bool,
    ) {
        sqlx::query(
            "INSERT INTO surveys
                (id, created_by, title, description, status, start_at, end_at, closed_at)
             VALUES (?, ?, ?, 'Descripción', 'draft', ?, ?, ?)",
        )
        .bind(id)
        .bind(created_by)
        .bind(format!("Encuesta {id}"))
        .bind(FUTURE_START)
        .bind(FUTURE_END)
        .bind(closed_at)
        .execute(pool)
        .await
        .unwrap();

        sqlx::query(
            "INSERT INTO survey_versions
                (id, survey_id, version_number, status, title, created_by)
             VALUES (?, ?, 1, 'draft', ?, ?)",
        )
        .bind(id)
        .bind(id)
        .bind(format!("Encuesta {id}"))
        .bind(created_by)
        .execute(pool)
        .await
        .unwrap();

        if with_questions {
            for (question_id, position, kind, prompt, is_required) in [
                (id * 10 + 1, 1, "single_choice", "¿Sí o no?", true),
                (id * 10 + 2, 2, "short_text", "Comentario", false),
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
                (id * 10 + 1, id * 10 + 1, 1, "Sí"),
                (id * 10 + 2, id * 10 + 1, 2, "No"),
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

        sqlx::query("UPDATE surveys SET status = ?, current_version_id = ? WHERE id = ?")
            .bind(status)
            .bind(id)
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }

    fn request(method: &str, uri: &str, token: Option<&str>) -> Request<Body> {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "127.0.0.1:8080");
        if let Some(token) = token {
            builder = builder.header("cookie", format!("encuestas_session={token}"));
        }
        builder.body(Body::empty()).unwrap()
    }

    async fn send_with_headers(
        app: &Router,
        request: Request<Body>,
    ) -> (StatusCode, HeaderMap, Vec<u8>) {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
        let (status, _, bytes) = send_with_headers(app, request).await;
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        };
        (status, body)
    }

    #[tokio::test]
    async fn results_require_finished_survey_and_authorized_role() {
        let app = build_router(test_state().await);

        let (status, _) = send(
            &app,
            request("GET", "/api/surveys/2/results", Some("admin-token")),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "encuesta aún abierta");

        let (status, _) = send(
            &app,
            request("GET", "/api/surveys/1/results", Some("resp1-token")),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::FORBIDDEN,
            "respondedor no consulta reportes"
        );

        let (status, _) = send(
            &app,
            request("GET", "/api/surveys/4/results", Some("reg-a-token")),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "encuesta invisible");
    }

    #[tokio::test]
    async fn admin_sees_all_attempts_and_distributions() {
        let app = build_router(test_state().await);
        let (status, body) = send(
            &app,
            request("GET", "/api/surveys/1/results", Some("admin-token")),
        )
        .await;

        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scope"], "all");
        assert_eq!(body["counts"]["total"], 3);
        assert_eq!(body["counts"]["completed"], 2);
        assert_eq!(body["counts"]["expired"], 1);
        assert_eq!(body["counts"]["unanswered"], 0);
        assert_eq!(body["attempts"].as_array().unwrap().len(), 3);

        let version = &body["versions"][0];
        assert_eq!(version["version_number"], 1);
        assert_eq!(version["questions"][0]["answered"], 3);
        assert_eq!(version["questions"][0]["options"][0]["label"], "Sí");
        assert_eq!(version["questions"][0]["options"][0]["count"], 2);
        assert_eq!(version["questions"][0]["options"][1]["count"], 1);
        assert_eq!(version["questions"][1]["answered"], 1);
    }

    #[tokio::test]
    async fn registrar_only_sees_attempts_they_assigned() {
        let app = build_router(test_state().await);

        let (status, body) = send(
            &app,
            request("GET", "/api/surveys/1/results", Some("reg-a-token")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["scope"], "assigned_by_registrar");
        assert_eq!(body["counts"]["total"], 2);
        assert_eq!(body["counts"]["completed"], 1);
        assert_eq!(body["counts"]["expired"], 1);
        let ids = body["attempts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|attempt| attempt["id"].as_i64().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![1, 3]);

        let (status, body) = send(
            &app,
            request("GET", "/api/surveys/1/results", Some("reg-b-token")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["counts"]["total"], 1);
        assert_eq!(body["attempts"][0]["id"], 2);
        assert_eq!(
            body["versions"][0]["questions"][0]["options"][1]["count"],
            1
        );
    }

    #[tokio::test]
    async fn finished_by_clock_survey_can_be_reported() {
        let app = build_router(test_state().await);
        let (status, body) = send(
            &app,
            request("GET", "/api/surveys/3/results", Some("admin-token")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["counts"]["total"], 0);
        assert!(body["attempts"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn xlsx_download_returns_workbook_and_is_audited() {
        let state = test_state().await;
        let app = build_router(state.clone());
        let (status, headers, bytes) = send_with_headers(
            &app,
            request("GET", "/api/surveys/1/report.xlsx", Some("reg-a-token")),
        )
        .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], XLSX_MIME);
        assert!(
            headers["content-disposition"]
                .to_str()
                .unwrap()
                .contains("encuesta-1-resultados.xlsx")
        );
        assert!(bytes.starts_with(b"PK\x03\x04"), "debe ser un xlsx (zip)");
        assert!(bytes.len() > 1_000);

        let audits: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM audit_logs
             WHERE action = 'report.download' AND entity_id = 1",
        )
        .fetch_one(&state.pool)
        .await
        .unwrap();
        assert_eq!(audits, 1);
    }

    #[test]
    fn safe_cell_neutralizes_formulas_and_truncates() {
        assert_eq!(safe_cell("=1+1"), "'=1+1");
        assert_eq!(safe_cell("  +SUM(A1)"), "'  +SUM(A1)");
        assert_eq!(safe_cell("-2"), "'-2");
        assert_eq!(safe_cell("@cmd"), "'@cmd");
        assert_eq!(safe_cell("\t=1+1"), "'\t=1+1");
        assert_eq!(safe_cell("texto normal"), "texto normal");
        assert_eq!(safe_cell(""), "");

        let long = "a".repeat(EXCEL_CELL_LIMIT);
        let safe = safe_cell(&long);
        assert_eq!(safe.chars().count(), EXCEL_CELL_LIMIT);
        assert!(safe.ends_with('…'));
    }
}
