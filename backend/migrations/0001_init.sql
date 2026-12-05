-- Esquema inicial del sistema de encuestas.
-- Fuente de verdad del modelo de datos.
-- Instantes en UTC, texto ISO-8601 con milisegundos: YYYY-MM-DDTHH:MM:SS.sssZ
-- PRAGMA foreign_keys = ON se activa por conexión en Rust (SqliteConnectOptions).

CREATE TABLE users (
    id                   INTEGER PRIMARY KEY,
    username             TEXT    NOT NULL COLLATE NOCASE UNIQUE,
    display_name         TEXT    NOT NULL,
    password_hash        TEXT    NOT NULL,
    is_active            INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1)),
    must_change_password INTEGER NOT NULL DEFAULT 0 CHECK (must_change_password IN (0, 1)),
    hide_countdown       INTEGER NOT NULL DEFAULT 0 CHECK (hide_countdown IN (0, 1)),
    created_by           INTEGER REFERENCES users (id),
    created_at           TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at           TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE TABLE roles (
    id   INTEGER PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL
);

CREATE TABLE user_roles (
    user_id INTEGER NOT NULL REFERENCES users (id),
    role_id INTEGER NOT NULL REFERENCES roles (id),
    PRIMARY KEY (user_id, role_id)
);

CREATE INDEX ix_user_roles_role ON user_roles (role_id);

CREATE TABLE surveys (
    id                 INTEGER PRIMARY KEY,
    created_by         INTEGER NOT NULL REFERENCES users (id),
    title              TEXT    NOT NULL,
    description        TEXT,
    status             TEXT    NOT NULL DEFAULT 'draft'
                       CHECK (status IN ('draft', 'published', 'closed')),
    current_version_id INTEGER,
    start_at           TEXT    NOT NULL,
    end_at             TEXT    NOT NULL,
    published_at       TEXT,
    closed_at          TEXT,
    created_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at         TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    CHECK (end_at > start_at),
    FOREIGN KEY (current_version_id, id) REFERENCES survey_versions (id, survey_id)
);

CREATE INDEX ix_surveys_created_by ON surveys (created_by);

CREATE TABLE survey_versions (
    id             INTEGER PRIMARY KEY,
    survey_id      INTEGER NOT NULL REFERENCES surveys (id),
    version_number INTEGER NOT NULL CHECK (version_number > 0),
    status         TEXT    NOT NULL DEFAULT 'draft'
                   CHECK (status IN ('draft', 'published')),
    title          TEXT    NOT NULL,
    description    TEXT,
    published_at   TEXT,
    created_by     INTEGER NOT NULL REFERENCES users (id),
    created_at     TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (survey_id, version_number),
    UNIQUE (id, survey_id)
);

-- Como máximo un borrador editable por encuesta.
CREATE UNIQUE INDEX ux_survey_versions_one_draft
    ON survey_versions (survey_id) WHERE status = 'draft';

CREATE INDEX ix_survey_versions_survey ON survey_versions (survey_id);

CREATE TABLE questions (
    id                INTEGER PRIMARY KEY,
    survey_version_id INTEGER NOT NULL REFERENCES survey_versions (id) ON DELETE CASCADE,
    position          INTEGER NOT NULL CHECK (position >= 1),
    kind              TEXT    NOT NULL
                      CHECK (kind IN ('single_choice', 'multiple_choice', 'short_text', 'long_text')),
    prompt            TEXT    NOT NULL,
    help_text         TEXT,
    is_required       INTEGER NOT NULL DEFAULT 0 CHECK (is_required IN (0, 1)),
    UNIQUE (survey_version_id, position),
    UNIQUE (id, survey_version_id)
);

CREATE TABLE question_options (
    id          INTEGER PRIMARY KEY,
    question_id INTEGER NOT NULL REFERENCES questions (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL CHECK (position >= 1),
    label       TEXT    NOT NULL,
    UNIQUE (question_id, position),
    UNIQUE (id, question_id)
);

CREATE TABLE survey_assignments (
    id                INTEGER PRIMARY KEY,
    survey_id         INTEGER NOT NULL,
    survey_version_id INTEGER NOT NULL REFERENCES survey_versions (id),
    respondent_id     INTEGER NOT NULL REFERENCES users (id),
    assigned_by       INTEGER NOT NULL REFERENCES users (id),
    attempt_number    INTEGER NOT NULL CHECK (attempt_number > 0),
    status            TEXT    NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending', 'in_progress', 'completed', 'expired')),
    assigned_at       TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    started_at        TEXT,
    completed_at      TEXT,
    expired_at        TEXT,
    UNIQUE (survey_id, respondent_id, attempt_number),
    UNIQUE (id, survey_version_id),
    FOREIGN KEY (survey_version_id, survey_id) REFERENCES survey_versions (id, survey_id)
);

CREATE INDEX ix_assignments_respondent ON survey_assignments (respondent_id, status);
CREATE INDEX ix_assignments_assigned_by ON survey_assignments (assigned_by);
CREATE INDEX ix_assignments_survey ON survey_assignments (survey_id);

CREATE TABLE assignment_history (
    id            INTEGER PRIMARY KEY,
    assignment_id INTEGER NOT NULL REFERENCES survey_assignments (id),
    from_status   TEXT CHECK (from_status IS NULL OR from_status IN ('pending', 'in_progress', 'completed', 'expired')),
    to_status     TEXT NOT NULL CHECK (to_status IN ('pending', 'in_progress', 'completed', 'expired')),
    changed_by    INTEGER REFERENCES users (id),
    note          TEXT,
    changed_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX ix_assignment_history_assignment ON assignment_history (assignment_id);

CREATE TABLE responses (
    id                INTEGER PRIMARY KEY,
    assignment_id     INTEGER NOT NULL UNIQUE REFERENCES survey_assignments (id),
    survey_version_id INTEGER NOT NULL,
    status            TEXT    NOT NULL DEFAULT 'in_progress'
                      CHECK (status IN ('in_progress', 'completed')),
    created_at        TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at        TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    submitted_at      TEXT,
    UNIQUE (id, survey_version_id),
    FOREIGN KEY (assignment_id, survey_version_id)
        REFERENCES survey_assignments (id, survey_version_id)
);

CREATE TABLE response_answers (
    id                INTEGER PRIMARY KEY,
    response_id       INTEGER NOT NULL REFERENCES responses (id) ON DELETE CASCADE,
    survey_version_id INTEGER NOT NULL,
    question_id       INTEGER NOT NULL,
    value_text        TEXT,
    updated_at        TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    UNIQUE (response_id, question_id),
    UNIQUE (id, question_id),
    FOREIGN KEY (response_id, survey_version_id) REFERENCES responses (id, survey_version_id),
    FOREIGN KEY (question_id, survey_version_id) REFERENCES questions (id, survey_version_id)
);

CREATE TABLE response_answer_options (
    answer_id   INTEGER NOT NULL,
    question_id INTEGER NOT NULL,
    option_id   INTEGER NOT NULL,
    PRIMARY KEY (answer_id, option_id),
    FOREIGN KEY (answer_id, question_id)
        REFERENCES response_answers (id, question_id) ON DELETE CASCADE,
    FOREIGN KEY (option_id, question_id)
        REFERENCES question_options (id, question_id)
);

CREATE TABLE user_sessions (
    token_hash TEXT    PRIMARY KEY,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    last_seen_at TEXT,
    expires_at TEXT    NOT NULL,
    revoked_at TEXT
);

CREATE INDEX ix_user_sessions_user ON user_sessions (user_id);

CREATE TABLE audit_logs (
    id            INTEGER PRIMARY KEY,
    actor_user_id INTEGER REFERENCES users (id),
    action        TEXT    NOT NULL,
    entity_type   TEXT    NOT NULL,
    entity_id     INTEGER,
    detail_json   TEXT,
    created_at    TEXT    NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
);

CREATE INDEX ix_audit_logs_created_at ON audit_logs (created_at);
CREATE INDEX ix_audit_logs_actor ON audit_logs (actor_user_id);

INSERT INTO roles (code, name) VALUES
    ('administrator', 'Administrador'),
    ('registrar', 'Registrador'),
    ('respondent', 'Respondedor');

-- Una versión publicada es inmutable.
CREATE TRIGGER trg_survey_versions_immutable_update
BEFORE UPDATE ON survey_versions
WHEN OLD.status = 'published'
BEGIN
    SELECT RAISE(ABORT, 'survey_versions: published versions are immutable');
END;

CREATE TRIGGER trg_survey_versions_immutable_delete
BEFORE DELETE ON survey_versions
WHEN OLD.status = 'published'
BEGIN
    SELECT RAISE(ABORT, 'survey_versions: published versions cannot be deleted');
END;

-- Preguntas y opciones de versiones publicadas no se pueden alterar.
CREATE TRIGGER trg_questions_no_insert_published
BEFORE INSERT ON questions
WHEN (SELECT status FROM survey_versions WHERE id = NEW.survey_version_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'questions: cannot add questions to a published version');
END;

CREATE TRIGGER trg_questions_no_update_published
BEFORE UPDATE ON questions
WHEN (SELECT status FROM survey_versions WHERE id = OLD.survey_version_id) = 'published'
   OR (SELECT status FROM survey_versions WHERE id = NEW.survey_version_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'questions: cannot modify a published version');
END;

CREATE TRIGGER trg_questions_no_delete_published
BEFORE DELETE ON questions
WHEN (SELECT status FROM survey_versions WHERE id = OLD.survey_version_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'questions: cannot remove questions from a published version');
END;

CREATE TRIGGER trg_question_options_no_insert_published
BEFORE INSERT ON question_options
WHEN (SELECT v.status
      FROM questions q
      JOIN survey_versions v ON v.id = q.survey_version_id
      WHERE q.id = NEW.question_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'question_options: cannot add options to a published version');
END;

CREATE TRIGGER trg_question_options_no_update_published
BEFORE UPDATE ON question_options
WHEN (SELECT v.status
      FROM questions q
      JOIN survey_versions v ON v.id = q.survey_version_id
      WHERE q.id = OLD.question_id) = 'published'
   OR (SELECT v.status
       FROM questions q
       JOIN survey_versions v ON v.id = q.survey_version_id
       WHERE q.id = NEW.question_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'question_options: cannot modify a published version');
END;

CREATE TRIGGER trg_question_options_no_delete_published
BEFORE DELETE ON question_options
WHEN (SELECT v.status
      FROM questions q
      JOIN survey_versions v ON v.id = q.survey_version_id
      WHERE q.id = OLD.question_id) = 'published'
BEGIN
    SELECT RAISE(ABORT, 'question_options: cannot remove options from a published version');
END;

-- El puntero de versión vigente solo puede apuntar a una versión publicada.
CREATE TRIGGER trg_surveys_current_version_insert
BEFORE INSERT ON surveys
WHEN NEW.current_version_id IS NOT NULL
 AND (SELECT status FROM survey_versions WHERE id = NEW.current_version_id) <> 'published'
BEGIN
    SELECT RAISE(ABORT, 'surveys: current_version_id must reference a published version');
END;

CREATE TRIGGER trg_surveys_current_version_update
BEFORE UPDATE OF current_version_id ON surveys
WHEN NEW.current_version_id IS NOT NULL
 AND (SELECT status FROM survey_versions WHERE id = NEW.current_version_id) <> 'published'
BEGIN
    SELECT RAISE(ABORT, 'surveys: current_version_id must reference a published version');
END;

-- Una respuesta enviada y una asignación completada quedan bloqueadas.
CREATE TRIGGER trg_assignments_completed_immutable
BEFORE UPDATE ON survey_assignments
WHEN OLD.status = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'survey_assignments: completed assignments are immutable');
END;

CREATE TRIGGER trg_responses_completed_immutable
BEFORE UPDATE ON responses
WHEN OLD.status = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'responses: completed responses are immutable');
END;

CREATE TRIGGER trg_response_answers_locked_insert
BEFORE INSERT ON response_answers
WHEN (SELECT status FROM responses WHERE id = NEW.response_id) = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'response_answers: response is completed');
END;

CREATE TRIGGER trg_response_answers_locked_update
BEFORE UPDATE ON response_answers
WHEN (SELECT status FROM responses WHERE id = OLD.response_id) = 'completed'
   OR (SELECT status FROM responses WHERE id = NEW.response_id) = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'response_answers: response is completed');
END;

CREATE TRIGGER trg_response_answers_locked_delete
BEFORE DELETE ON response_answers
WHEN (SELECT status FROM responses WHERE id = OLD.response_id) = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'response_answers: response is completed');
END;

CREATE TRIGGER trg_response_answer_options_locked_insert
BEFORE INSERT ON response_answer_options
WHEN (SELECT r.status
      FROM responses r
      JOIN response_answers a ON a.response_id = r.id
      WHERE a.id = NEW.answer_id) = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'response_answer_options: response is completed');
END;

CREATE TRIGGER trg_response_answer_options_locked_delete
BEFORE DELETE ON response_answer_options
WHEN (SELECT r.status
      FROM responses r
      JOIN response_answers a ON a.response_id = r.id
      WHERE a.id = OLD.answer_id) = 'completed'
BEGIN
    SELECT RAISE(ABORT, 'response_answer_options: response is completed');
END;
