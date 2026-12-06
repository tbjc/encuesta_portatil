# Arquitectura

Estado: fases 1–9. Diseño en `docs/`, migraciones aplicadas, autenticación con sesiones operativa (`/api/auth/*`, `create-admin`), CRUD de encuestas con versionado inmutable (`/api/surveys/*`), respondedores con asignaciones por intento (`/api/respondents`, `/api/assignments`), cuestionario con guardado automático y vencimiento (`/api/my/assignments`), resultados JSON y exportación XLSX (`/api/surveys/:id/results`, `/api/surveys/:id/report.xlsx`). La SPA Angular incluye login, cambio obligatorio de contraseña, listado y panel de resultados para administrador/registrador, y listado de asignaciones con cuestionario, autoguardado y envío para respondedores. Incluye creación y edición de encuestas, publicación/cierre, asignación de respondedores y registro de respondedores nuevos desde la SPA.
La fuente de verdad del esquema es `backend/migrations/0001_init.sql`.

## Componentes

| Componente | Tecnología | Responsabilidad |
|---|---|---|
| Backend | Rust, Tokio, Axum, SQLx (SQLite) | API REST, sesiones, autorización, reglas de negocio, generación XLSX |
| Frontend | Angular + TypeScript | SPA accesible servida desde el ejecutable |
| Persistencia | SQLite externa (`data/encuestas.db`) | Datos que sobreviven a actualizar el ejecutable |
| Empaquetado | `rust-embed` | JS, CSS, fuentes, imágenes y `index.html` dentro del binario |

Crates previstos: `axum`, `tokio`, `sqlx` (features `sqlite`, `runtime-tokio`, `chrono`), `argon2`, `rust-embed`, `mime_guess`, `tower-http`, `serde`, `chrono`, `chrono-tz`, `rust_xlsxwriter`, `tracing`, `rand`, `sha2`, `subtle`.
No agregar dependencias sin justificar en `docs/decisiones.md`.

## Estructura del repositorio (propuesta)

```
backend/
  Cargo.toml
  migrations/0001_init.sql
  src/
    main.rs            # arranque, configuración, router
    config.rs          # flags/env, resolución de rutas
    db.rs              # pool SQLx, PRAGMA foreign_keys/WAL, migraciones
    auth/              # Argon2id, sesiones, extractor de identidad
    routes/            # routers por área (auth, users, surveys, assignments, reports)
    services/          # reglas de negocio y transacciones
    reports/           # generación XLSX
    static_assets.rs   # rust-embed, MIME, caché, fallback SPA
frontend/              # app Angular; build copiado al embed del backend
docs/
data/                  # BD externa, ignorada por Git
```

`backend/src/routes`, `handlers`, `services`, `models`, `database`, `middleware` era una sugerencia; se agrupa por dominio y no se crean capas vacías.

## Configuración

Precedencia: flag de CLI > variable de entorno > valor por defecto.

| Opción | Flag | Variable | Default |
|---|---|---|---|
| Bind | `--bind` | `ENCUESTAS_BIND` | `0.0.0.0:8080` |
| Base de datos | `--db` | `ENCUESTAS_DB_PATH` | `<dir del ejecutable>/data/encuestas.db` |
| Zona horaria de presentación | `--tz` | `ENCUESTAS_TZ` | `America/Mexico_City` |

- La ruta de la BD se resuelve desde `std::env::current_exe()`, nunca desde el directorio de trabajo.
- Se crea `data/` si no existe. La BD nunca se embebe en el ejecutable.
- Los instantes se guardan en UTC (`YYYY-MM-DDTHH:MM:SS.sssZ`); la zona configurada solo afecta presentación y reportes.
- Arranque: si no hay ningún usuario `administrator`, se indica ejecutar `encuestas-server create-admin` (contraseña por stdin, nunca por argumento).
- Migraciones embebidas con `sqlx::migrate!` al iniciar.

## Acceso LAN y despliegue

- El servidor escucha en `0.0.0.0:8080` para permitir otros equipos de la red local.
- Documentar regla de entrada en el firewall de Windows para el puerto elegido; el programa **no** modifica el firewall.
- HTTP en LAN no cifra credenciales ni respuestas. Para uso fuera de una LAN de confianza, desplegar detrás de un proxy HTTPS (p. ej. Caddy) y activar cookies `Secure`. No exponer el puerto a Internet por defecto.
- La computadora anfitriona debe permanecer encendida y conectada.

## Autenticación y sesiones

- Login con `username` + contraseña (`username` único, `COLLATE NOCASE`).
- Hash Argon2id (parámetros OWASP: m=19456 KiB, t=2, p=1). Nunca se devuelve el hash.
- Token de sesión: 32 bytes aleatorios (base64url) al cliente; en la BD solo se guarda su SHA-256 como `user_sessions.token_hash`.
- Cookie `encuestas_session`: `HttpOnly`, `SameSite=Strict`, `Path=/`, `Max-Age` 12 h; `Secure` cuando el despliegue sea HTTPS.
- CSRF: `SameSite=Strict` + validación de `Origin`/`Host` en métodos mutantes. La API no acepta peticiones autenticadas cross-origin.
- Rate limiting de login en memoria: por IP y por usuario (5 fallos/15 min → 429 durante 15 min). Se reinicia con el proceso; aceptable para LAN. Registro en `audit_logs` de logins fallidos y bloqueos.
- `must_change_password = 1` en cuentas creadas/reseteadas: solo `auth/me` y cambio de contraseña hasta actualizarla.
- Logout revoca la sesión. Sesiones vencidas/revocadas se rechazan en cada petición; la purga física de filas queda como tarea de mantenimiento pendiente (no afecta la seguridad).

## Autorización

- La identidad y los roles salen siempre de la sesión; se ignoran `user_id`, `created_by`, `assigned_by` o roles del cuerpo.
- Cada handler valida RBAC **y** propiedad del recurso. Ocultar botones en Angular no es control de seguridad.
- El registrador crea únicamente cuentas `respondent`; no puede crear ni modificar administradores u otros registradores.
- Matriz de permisos y regla de ámbito de reportes en `docs/modelo-datos.md`.

## API (contrato por fases)

| Método | Ruta | Quién | Nota |
|---|---|---|---|
| POST | `/api/auth/login` | público | rate limited |
| POST | `/api/auth/logout` | autenticado | revoca sesión |
| GET | `/api/auth/me` | autenticado | usuario, roles, preferencias |
| POST | `/api/auth/change-password` | autenticado | exige contraseña actual |
| PATCH | `/api/me/preferences` | autenticado | `hide_countdown` |
| GET | `/api/health` | público | estado del servicio y BD |
| GET/POST | `/api/users` | admin | crear con rol explícito |
| PATCH | `/api/users/:id` | admin | nombre, activo, rol |
| POST | `/api/users/:id/reset-password` | admin | contraseña temporal |
| GET | `/api/respondents` | admin, registrador | solo datos mínimos de respondedores activos; paginado |
| POST | `/api/respondents` | admin, registrador | fuerza rol `respondent` |
| GET | `/api/surveys` | admin, registrador | registrador: del admin + propias; paginado |
| POST | `/api/surveys` | admin, registrador | crea en borrador |
| GET | `/api/surveys/:id` | según visibilidad | incluye borrador y versión vigente |
| PUT | `/api/surveys/:id` | admin o creador | contenido publicado → nueva versión borrador; horario editable hasta cierre |
| POST | `/api/surveys/:id/publish` | admin o creador | valida preguntas y horario |
| POST | `/api/surveys/:id/close` | admin o creador | cierre anticipado |
| POST | `/api/surveys/:id/assignments` | admin o creador | `respondent_ids[]`; nueva asignación = nuevo intento |
| GET | `/api/assignments` | admin, registrador | registrador: solo `assigned_by = yo`; paginado |
| GET | `/api/assignments/:id` | admin, registrador, respondedor | respondedor solo la propia |
| GET | `/api/surveys/:id/results` | admin, registrador | ámbito de reportes; JSON |
| GET | `/api/surveys/:id/report.xlsx` | admin, registrador | mismo ámbito; descarga |
| GET | `/api/audit-logs` | admin | paginado |
| GET | `/api/my/assignments` | respondedor | asignaciones propias; paginado |
| GET | `/api/my/assignments/:id` | respondedor | cuestionario de su versión + respuestas guardadas |
| PUT | `/api/my/assignments/:id/answers/:question_id` | respondedor | guardado automático idempotente |
| POST | `/api/my/assignments/:id/submit` | respondedor | cierra el intento |

`GET /api/admin/responses` del prompt se sustituye por `/api/surveys/:id/results` para aplicar autorización por encuesta y evitar un endpoint global filtrable.

### Paginación

- Listados paginados: `/api/surveys`, `/api/respondents`, `/api/assignments`, `/api/my/assignments`.
- Parámetros: `limit` (1–200, por defecto 50) y `offset` (≥0, por defecto 0). Valores inválidos → 400.
- La respuesta sigue siendo un arreglo JSON; el total visible va en la cabecera `X-Total-Count`.
- Orden estable con desempate por `id`, y el conteo respeta la misma visibilidad por rol que el listado.

## Versionado de encuestas

- `survey_versions` es inmutable una vez publicada (triggers de BD).
- Editar contenido de una encuesta publicada crea una versión `draft` nueva copiando preguntas y opciones; el borrador se edita libremente.
- Publicar el borrador: pasa a `published`, `surveys.current_version_id` apunta a ella. Versiones publicadas anteriores quedan para historial.
- Solo puede existir un borrador por encuesta (índice único parcial).
- Cambiar `start_at`/`end_at` es metadato de la encuesta, no crea versión; se audita y solo se permite antes del cierre.
- Toda asignación fija `survey_version_id`; toda respuesta y respuesta de pregunta quedan ligadas a esa versión (FK compuestas).
- Asignar usa la versión vigente publicada.

## Guardado automático y vencimiento

1. Angular envía `PUT .../answers/:question_id` al cambiar una respuesta (debounce corto).
2. Rust valida sesión, rol, propiedad de la asignación, estado (`pending`/`in_progress`), versión y **reloj del servidor** contra el fin efectivo (`min(end_at, closed_at)`).
3. En una transacción: crea la respuesta si no existe, marca la asignación `in_progress` con historial, hace upsert de la respuesta de la pregunta y de las opciones marcadas.
4. Responde con `saved_at` del servidor; solo entonces Angular muestra "Respuesta guardada".
5. Reintentos: el `PUT` es idempotente (mismo valor no duplica). Última escritura gana por pregunta. Tras vencer responde 409 y Angular deja de reintentar, distinguiendo cambios locales no sincronizados.

- El envío final (`submit`) valida preguntas obligatorias y marca respuesta y asignación como `completed`; desde ahí son inmutables.
- Limpiar una respuesta (texto vacío o lista de opciones vacía) elimina su fila; no crea una respuesta si no existía.
- El vencimiento lógico se evalúa en cada lectura/escritura; un job opcional cada 60 s persiste `expired` en asignaciones, pero la aplicación del plazo no depende de él. Un intento de escritura tras el plazo persiste `expired` con historial y responde 409; las lecturas solo derivan el estado sin escribir.
- `GET /api/my/assignments/:id` incluye `server_time` para que Angular sincronice el cronómetro con el reloj del servidor.
- El seguimiento de staff (`/api/assignments`) devuelve `status` (almacenado) y `effective_status` (derivado por cierre/vencimiento); leer nunca reescribe la fila.
- Respuestas parciales confirmadas antes del cierre se conservan.

## Informes XLSX

- Disponibles solo si la encuesta terminó (cierre manual o `now >= end_at`); si sigue abierta responden 409.
- `GET /api/surveys/:id/results` expone el mismo ámbito en JSON: metadatos, conteos, versiones con preguntas y distribución, y una fila por intento con sus respuestas.
- El registrador recibe únicamente intentos con `assigned_by = él`; el administrador recibe todos. Un respondedor recibe 403.
- Generados en Rust con `rust_xlsxwriter`; nunca en el navegador.
- Hojas: `Resumen`, `Respuestas`, `Intentos`.
- Todo texto de usuario se escribe como celda de tipo texto; además se prefija `'` si empieza con `=`, `+`, `-` o `@` para neutralizar fórmulas. Nunca se usa la API de fórmulas con datos del usuario.
- Se audita cada descarga como `report.download` (formato, ámbito y número de intentos). Ver `docs/modelo-datos.md` para el ámbito de visibilidad.

## Frontend Angular

- Rutas implementadas: `/login`, `/encuestas`, `/encuestas/nueva`, `/encuestas/:id/editar`, `/encuestas/:id/asignar`, `/encuestas/:id/resultados`, `/mis-encuestas`, `/mis-encuestas/:id` y `/sin-acceso`.
- Guards de sesión y de rol; el servidor revalida todo. Cada rol es enviado a su panel: administrador/registrador a `/encuestas` y respondedor a `/mis-encuestas`.
- Login con cambio obligatorio de contraseña cuando `must_change_password = 1`.
- Listado de encuestas paginado con estado, fechas locales y acceso a resultados solo cuando la encuesta terminó.
- Panel de resultados: conteos, distribución por pregunta y versión, intentos con respuestas y descarga XLSX mediante enlace autenticado.
- Formulario de encuesta: creación y edición con preguntas de opción única, opción múltiple, texto corto y texto largo; guarda borradores, publica la versión inmutable y cierra la encuesta con confirmación en línea. Las fechas se capturan en hora local y se envían en UTC.
- Asignaciones: búsqueda de respondedores activos, selección múltiple y creación de un intento nuevo por respondedor; tabla de intentos de la encuesta. El backend limita al registrador a las asignaciones que él creó.
- Registro de respondedores: formulario en el panel de asignación que crea la cuenta con rol `respondent`, contraseña inicial y cambio obligatorio; el nuevo respondedor queda marcado para asignar.
- Respondedor: listado paginado de sus asignaciones con estado del intento y cuestionario de la versión asignada.
- Cuestionario: opción única, opción múltiple, texto corto y texto largo; guardado automático con debounce de 700 ms y volcado al salir del campo; escrituras encoladas por pregunta para que el último cambio gane.
- Estado de guardado por pregunta (`Cambios sin guardar`, `Guardando`, `Guardado`, error) en región `aria-live="polite"`; los cambios locales no se muestran como confirmados.
- Cronómetro visual calculado con la hora del servidor y `end_at`, oculto con `aria-hidden` para no anunciar cada segundo; se respeta `hide_countdown`. La fecha de cierre se anuncia una sola vez y el backend sigue siendo la autoridad.
- Envío con confirmación en línea; error 409 por vencimiento o envío previo cambia la vista a solo lectura y conserva lo guardado.
- Formularios con HTML semántico, `fieldset`/`legend`, errores asociados, foco visible y gestión de foco al navegar y al cargar vistas.
- Lectura de preguntas con Web Speech API solo por acción manual, con controles para detenerla: pendiente.
- Pruebas manuales con teclado + NVDA (Firefox/Chrome) documentadas en `docs/accesibilidad.md` (fase 10).

## Empaquetado

- `scripts/build.ps1` ejecuta `npm ci` (opcional con `-SkipInstall`), `ng build`, copia el build a `backend/webdist/` y compila el ejecutable en modo release.
- `backend/webdist/README.md` se conserva para que un clon sin frontend compilado pueda ejecutar `cargo build`/`cargo test`; en ese estado la SPA responde 503.
- `rust-embed` embebe todos los assets compilados; `mime_guess` resuelve el tipo de contenido.
- El router sirve `/api/*` primero y luego los assets embebidos; fallback a `index.html` solo para `GET` que no sea `/api/*` y que acepte HTML.
- `Cache-Control: no-cache` para `index.html`, `immutable` para assets con hash, y `max-age=3600` para el resto. Se envía `X-Content-Type-Options: nosniff`.
- El ejecutable es autocontenido respecto al frontend; la BD queda externa.

## Fases

1. Inspección y propuesta — completado.
2. Decisiones, modelo de datos y migraciones — completado.
3. Scaffold Rust + Angular — completado.
4. Capa de datos y migraciones en ejecución — completado.
5. Autenticación, sesiones y autorización — completado.
6. CRUD de encuestas y versionado — completado.
7. Respondedores y asignaciones — completado.
8. Cuestionario con guardado automático y vencimiento — completado.
9. Paneles y resultados administrativos — completado; incluye cuestionario Angular para respondedores, formulario de encuestas, asignación de respondedores y registro de respondedores nuevos. Falta la edición avanzada de usuarios (altas de personal y activación/desactivación).
10. Accesibilidad y pruebas manuales.
11. Build portable y documentación final — empaquetado base completado; guía LAN y pruebas de instalación pendientes.
