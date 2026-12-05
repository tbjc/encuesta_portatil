# Modelo de datos

Fuente de verdad: `backend/migrations/0001_init.sql`.
Convenciones: IDs `INTEGER` autoincrementales; booleanos `INTEGER 0/1`; instantes UTC en texto ISO-8601 `YYYY-MM-DDTHH:MM:SS.sssZ` (comparables lexicográficamente).

## Diagrama

```mermaid
erDiagram
    users ||--o{ user_roles : tiene
    roles ||--o{ user_roles : asigna
    users ||--o{ surveys : crea
    surveys ||--o{ survey_versions : versiona
    survey_versions ||--o{ questions : contiene
    questions ||--o{ question_options : ofrece
    surveys ||--o{ survey_assignments : asigna
    survey_versions ||--o{ survey_assignments : fija
    users ||--o{ survey_assignments : responde
    users ||--o{ survey_assignments : asigna_registrador
    survey_assignments ||--o{ assignment_history : registra
    survey_assignments ||--|| responses : produce
    responses ||--o{ response_answers : contiene
    response_answers ||--o{ response_answer_options : marca
    question_options ||--o{ response_answer_options : elegida
    users ||--o{ user_sessions : abre
    users ||--o{ audit_logs : actua
```

## Tablas

### Identidad

- **users**: `username` único (NOCASE), `display_name`, `password_hash` (PHC Argon2id), `is_active`, `must_change_password`, `hide_countdown`, `created_by`, timestamps.
- **roles**: catálogo fijo `administrator`, `registrar`, `respondent`.
- **user_roles**: PK compuesta. El servicio impone una sola asignación de rol por usuario; la tabla permite evolucionar sin migración.
- **user_sessions**: `token_hash` (SHA-256, nunca el token), `user_id`, `expires_at`, `last_seen_at`, `revoked_at`.
- **audit_logs**: `actor_user_id` (NULL para sistema), `action`, `entity_type`, `entity_id`, `detail_json`, `created_at`. No guarda contraseñas, tokens ni contenido de respuestas.

### Encuestas

- **surveys**: `created_by`, `title`, `description`, `status` (draft/published/closed), `current_version_id` (versión vigente publicada), `start_at`, `end_at` (CHECK `end_at > start_at`), `published_at`, `closed_at`.
- **survey_versions**: `survey_id`, `version_number`, `status` (draft/published), snapshot de `title`/`description`, `published_at`, `created_by`. Inmutable al publicarse (triggers).
- **questions**: `survey_version_id`, `position`, `kind` (`single_choice`, `multiple_choice`, `short_text`, `long_text`), `prompt`, `help_text`, `is_required`.
- **question_options**: `question_id`, `position`, `label`.

### Asignaciones e intentos

- **survey_assignments**: `survey_id`, `survey_version_id`, `respondent_id`, `assigned_by`, `attempt_number`, `status`, `assigned_at`, `started_at`, `completed_at`, `expired_at`.
  - `UNIQUE(survey_id, respondent_id, attempt_number)`.
  - `UNIQUE(id, survey_version_id)` y FK compuesta `(survey_version_id, survey_id)`: la versión asignada debe ser de la misma encuesta.
  - Reasignar crea otra fila con `attempt_number + 1`; no toca la anterior.
- **assignment_history**: `assignment_id`, `from_status`, `to_status`, `changed_by` (NULL si lo hace el sistema por vencimiento), `note`, `changed_at`.
- **responses**: `assignment_id` **UNIQUE**, `survey_version_id` (coincide con la asignación por FK compuesta), `status` (in_progress/completed), `submitted_at`.
- **response_answers**: `response_id`, `question_id`, `value_text`; `UNIQUE(response_id, question_id)`. FK compuestas garantizan que la pregunta pertenece a la versión de la respuesta.
- **response_answer_options**: `(answer_id, question_id, option_id)`; garantiza que la opción pertenece a la misma pregunta.

## Estados

Encuesta (`surveys.status`), independiente de la asignación:

```
draft ──publish──> published ──close──> closed
                     │
                     └── al llegar end_at: cerrada lógicamente (sin cambiar status)
```

- `closed` es cierre manual anticipado. El vencimiento por reloj no reescribe el estado; el fin efectivo es `min(end_at, closed_at)`.
- Una encuesta no se elimina ni se reabre.

Versión (`survey_versions.status`): `draft → published`. Publicada = inmutable.

Asignación (`survey_assignments.status`):

```
pending ──primer guardado──> in_progress ──submit──> completed
   │                            │
   └──────── vencimiento ───────┴──> expired
```

- `completed` y `expired` son terminales. No se reabre: se crea una asignación nueva.
- `expired` se persiste de forma perezosa/job; las lecturas derivan el estado si el plazo ya venció.

Respuesta (`responses.status`): `in_progress → completed`. `completed` inmutable; prohibido editar asignación/respuesta completada (triggers).

## Invariantes garantizados por la BD

1. `end_at > start_at`.
2. Versiones publicadas, sus preguntas y opciones no se modifican ni borran.
3. Máximo un borrador por encuesta.
4. `current_version_id` solo apunta a una versión publicada de la misma encuesta.
5. La versión asignada pertenece a la encuesta asignada.
6. Una sola respuesta principal por asignación.
7. Las respuestas y opciones marcadas pertenecen a la versión/pregunta correctas.
8. Asignaciones y respuestas completadas son inmutables.
9. Usuarios, encuestas, versiones, asignaciones y respuestas no se borran en cascada salvo borradores y sesiones.

Lo que la BD no puede validar (y valida Rust): identidad/roles de la sesión, ventana temporal del servidor, tipo de respuesta según `kind`, obligatoriedad, autorización de registrador, rate limiting.

## Matriz de permisos

| Acción | Administrador | Registrador | Respondedor |
|---|---|---|---|
| Ver encuestas | todas | creadas por admin + propias | solo asignadas y vigentes |
| Crear/editar encuestas | sí | propias (versionado) | no |
| Publicar/cerrar | sí | propias | no |
| Gestionar usuarios | todos | solo crear respondedores | no |
| Crear asignaciones | sí | encuestas visibles | no |
| Ver seguimiento | todos los intentos | solo `assigned_by = yo` | propias |
| Ver contenido de respuestas | todas | encuestas del admin + propias, **solo intentos que él asignó** | solo las propias |
| Exportar XLSX | todas las encuestas | encuestas del admin + propias, solo sus intentos | no |
| Auditoría | sí | no | no |

La restricción del registrador a sus propios intentos evita exponer los respondedores de otro registrador, aun cuando la encuesta sea del administrador. Confirmado: se filtra por `assigned_by = registrador`.

## Informes: mapeo de estados

| Situación | Etiqueta |
|---|---|
| Asignación `completed` con respuesta enviada | Completada |
| Asignación sin respuesta (pendiente o vencida) | Sin responder |
| Respuesta `in_progress` y plazo vencido/cerrado | Vencida |
| Respuesta `in_progress` con plazo abierto (no exportable aún) | Incompleta |

- Solo se exporta con encuesta terminada (`closed` o `now >= end_at`).
- Cada asignación = un intento independiente, una fila; nunca se sobrescribe.
- El archivo refleja el estado de la BD al generarlo.
- Hojas: `Resumen` (metadatos, horarios en UTC y zona local, conteos y distribución por pregunta), `Respuestas` (una fila por intento, columnas por pregunta) y `Intentos` (historial de estados).
- Texto de usuario siempre como celda de texto; prefijo `'` ante `= + - @` y caracteres de control iniciales. Excel no evalúa fórmulas en celdas de texto.
- Límite de celda Excel: textos mayores a 32 767 caracteres se truncan de forma visible.

## Retención y privacidad

- Nada se borra al actualizar el ejecutable; la BD es externa.
- Usuarios se desactivan, no se eliminan.
- Encuestas y respuestas históricas se conservan; reasignar nunca copia ni sobrescribe respuestas previas.
- Auditoría de: login fallido/bloqueo, cambios de permisos, alta/baja lógica de usuarios, creación/edición/publicación/cierre de encuestas, asignaciones, descargas de reportes y cambios de contraseña.
- No se registran contraseñas, tokens ni contenido de respuestas en logs.

## Restricciones descartadas a propósito

- `UNIQUE(survey_id, respondent_id)` global: prohibido por la regla de intentos por asignación (un respondedor puede tener varios intentos si se le reasigna).
- Unicidad por `survey_version + respondent_id`: no aplica; dos registradores pueden asignar la misma encuesta al mismo respondedor y son intentos distintos.
