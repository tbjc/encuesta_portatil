# Prompt principal para OpenCode: Sistema portátil de encuestas

Actúa como arquitecto de software y desarrollador senior full-stack. Vas
a construir un sistema de encuestas web portátil, seguro y accesible.
Antes de modificar archivos, inspecciona el repositorio, identifica qué
existe y presenta un plan breve. No sobrescribas trabajo existente sin
entenderlo. Si el repositorio está vacío, crea la estructura descrita
aquí.

## 1. Objetivo del producto

Construir una aplicación de encuestas que se ejecute desde una memoria
USB o unidad externa en una computadora anfitriona. El producto final
debe tener un único ejecutable principal de backend que: - Inicie un
servidor HTTP accesible desde otras computadoras de la misma red
local. - Sirva el frontend Angular compilado como archivos estáticos
embebidos en el ejecutable. - Exponga una API REST implementada en
Rust. - Use SQLite como persistencia.

Los clientes de la red solo necesitan un navegador moderno; no deben
instalar Rust, Node ni Angular. La computadora anfitriona debe
permanecer encendida y conectada a la red mientras se use el sistema.

Tecnologías objetivo: - Frontend: Angular y TypeScript. - Backend: Rust,
Tokio y Axum. - Persistencia: SQLite mediante SQLx. - Contraseñas:
Argon2id. - Frontend embebido: `rust-embed` o alternativa mantenida
equivalente, sirviendo correctamente JS, CSS, fuentes, imágenes y demás
assets; incluir fallback de rutas SPA. - Puerto configurable, por
defecto 8080, escuchando en `0.0.0.0` para permitir acceso LAN. - Base
de datos externa al ejecutable, por ejemplo `data/encuestas.db`, para
que actualizar el ejecutable no borre los datos.

No afirmes que el sistema es seguro para Internet pública por el mero
hecho de escuchar en la LAN. Documenta los riesgos de HTTP sin TLS y las
opciones de despliegue HTTPS. No expongas el servicio a Internet por
defecto.

## 2. Roles y permisos

Hay tres roles: `administrator`, `registrar` y `respondent`.

### Administrador

-   Puede crear, consultar, editar, publicar, cerrar y administrar todas
    las encuestas.
-   Puede ver encuestas creadas por cualquier usuario.
-   Puede administrar cuentas: crear, editar, desactivar y restablecer
    credenciales.
-   Puede consultar todas las respuestas y estadísticas globales.
-   Puede consultar todas las asignaciones y auditorías.
-   Es el único rol autorizado para consultar el contenido de resultados
    y respuestas globales.

### Registrador

-   Puede crear encuestas.
-   Puede ver todas las encuestas creadas por administradores y
    únicamente las encuestas creadas por él mismo.
-   No puede ver ni modificar encuestas creadas por otros registradores.
-   Puede editar sus propias encuestas conforme a las reglas de
    publicación/versionado.
-   Puede buscar respondedores existentes y asignarles encuestas
    visibles.
-   Puede registrar respondedores nuevos; la cuenta queda disponible
    inmediatamente.
-   Puede consultar el seguimiento de sus propias asignaciones (por
    ejemplo, pendiente, en progreso, completada o vencida).
-   No puede administrar administradores ni otros registradores.
-   No puede consultar el contenido de las respuestas ni resultados
    globales.

### Respondedor

-   Inicia sesión con usuario y contraseña.
-   Solo puede ver encuestas que tenga asignadas y que estén dentro de
    su periodo de disponibilidad.
-   Puede responder sus cuestionarios y consultar el estado/historial
    propio permitido.
-   No puede consultar respuestas de otras personas ni encuestas no
    asignadas.

### Reglas de propiedad

-   `surveys.created_by` identifica quién creó la encuesta.
-   `survey_assignments.assigned_by` identifica quién realizó cada
    asignación. La propiedad de la encuesta y la propiedad de la
    asignación son conceptos distintos.
-   Un registrador puede asignar una encuesta creada por el
    administrador a sus propios respondedores. Otro registrador puede
    hacer sus propias asignaciones de esa misma encuesta. Cada
    registrador solo administra y ve el seguimiento de las asignaciones
    que él creó; el administrador ve todo.
-   El backend debe obtener el usuario y los roles desde la sesión
    autenticada. Nunca confíes en `user_id`, `created_by`,
    `assigned_by`, rol o permisos enviados por el cliente para autorizar
    operaciones.
-   Implementa autorización a nivel de recurso, no solo ocultando
    botones en Angular.

## 3. Reglas de encuestas, horarios y vencimiento

Cada encuesta tiene: - `start_at`: fecha y hora de inicio. - `end_at`:
fecha y hora de finalización. - Debe cumplirse `end_at > start_at`. -
Guarda timestamps de manera consistente en UTC y muestra las fechas en
una zona horaria configurable/documentada. - Antes de `start_at`, no se
puede responder. - Entre `start_at` y `end_at`, un respondedor asignado
puede responder. - Al alcanzar `end_at`, se cierra para todos los
respondedores. - El backend Rust es la autoridad del tiempo. El reloj y
el cronómetro del navegador nunca autorizan una respuesta. - Rechaza
respuestas nuevas o cambios que lleguen después del vencimiento, incluso
si la pestaña sigue abierta. - La comprobación debe ocurrir en cada
operación de guardado en el backend. No dependas de un proceso en
segundo plano para aplicar el cierre; el vencimiento lógico se determina
comparando la hora del servidor con `end_at`. Puedes añadir una tarea de
mantenimiento para actualizar estados derivados, pero no debe ser
requisito para hacer cumplir el plazo. - Al vencer, conserva todas las
respuestas que el servidor haya confirmado antes del cierre. No borres
ni descartes respuestas parciales. - Si la asignación no fue completada
al vencer, marca su estado como `expired`; las completadas siguen como
`completed`. - El frontend debe bloquear la edición al vencer y mostrar
una explicación accesible.

### Cronómetro y accesibilidad

-   Para respondedores que no sean ciegos, mostrar un cronómetro visual
    con el tiempo restante durante el cuestionario.
-   Para respondedores ciegos, no mostrar el cronómetro.
-   No anuncies cada segundo a través de lectores de pantalla. El tiempo
    restante no debe generar una región live ruidosa.
-   Comunica de forma accesible el cierre y el estado de guardado.
-   El cronómetro es solo informativo y visual; el servidor decide el
    vencimiento.
-   No infieras ni clasifiques discapacidad. Implementa una preferencia
    explícita de accesibilidad/perfil para ocultar el cronómetro, con
    valor predeterminado razonable y modificable por el usuario. No
    exijas revelar un diagnóstico médico para usar el sistema.

## 4. Guardado automático de respuestas

Regla confirmada: cada respuesta debe guardarse automáticamente en
cuanto el respondedor conteste o cambie una respuesta, sin botón manual
de guardar.

Flujo esperado: 1. El usuario responde una pregunta. 2. Angular envía la
respuesta al backend. 3. El backend autentica, autoriza, comprueba
asignación, versión y vigencia temporal. 4. Persiste la respuesta en
SQLite en una transacción. 5. Devuelve confirmación de guardado. 6. La
interfaz muestra "Respuesta guardada" o un estado equivalente, accesible
para teclado y lector de pantalla.

Requisitos: - Guardar progreso parcial; no exigir que el cuestionario
esté completo. - Actualizar la respuesta existente si el usuario la
modifica antes del vencimiento. - Evitar escrituras duplicadas o
condiciones de carrera; diseña claves e idempotencia adecuadas. - Si se
pierde conexión, conserva temporalmente los cambios pendientes en el
cliente y reintenta al recuperar conexión, con límites y manejo de
conflictos. No afirmes que un cambio está guardado en servidor hasta
recibir confirmación. - Si se recupera conexión después de `end_at`, no
envíes ni aceptes cambios vencidos. Informa que el tiempo terminó y
distingue entre respuestas confirmadas y cambios locales no
sincronizados. - No uses almacenamiento local como fuente definitiva de
respuestas. - Prueba guardados concurrentes, reintentos, desconexión y
vencimiento durante el cuestionario.

## 5. Regla de intentos y versiones: no asumir lo que no está definido

La intención previamente expresada fue que cada respondedor pueda
responder una encuesta una sola vez (`attempts = once`). Sin embargo,
una misma encuesta creada por un administrador puede ser asignada por
varios registradores. Antes de fijar restricciones únicas definitivas,
analiza esta ambigüedad y solicita una decisión si afecta al modelo:
¿una única respuesta por `survey_version + respondent_id` en todo el
sistema, o una respuesta por asignación/campaña/registrador?

Diseña el esquema para soportar versionado de encuestas. Una encuesta
publicada con respuestas no debe modificarse de forma que cambie el
significado histórico. Usa versiones inmutables o un mecanismo
equivalente. Las respuestas deben referenciar la versión exacta
contestada. No rompas datos históricos al editar una encuesta.

No impongas una restricción `UNIQUE(survey_id, respondent_id)` hasta
resolver la regla de intentos y campañas.

## 6. Accesibilidad: requisito de aceptación

El objetivo es que una persona ciega pueda completar de principio a fin
todas las tareas sin ayuda. Diseña con WCAG 2.2 AA como referencia y
prueba con lectores de pantalla reales.

-   HTML semántico; nombres, roles y estados accesibles.
-   Navegación completa por teclado, foco visible y orden lógico.
-   Formularios con `label`, `fieldset`, `legend`, instrucciones y
    errores asociados.
-   No depender solo del color, iconos o mouse.
-   Mensajes relevantes mediante regiones `aria-live` sin anuncios
    excesivos.
-   Al cambiar de pantalla o paso, gestionar el foco de forma
    predecible.
-   Login, recuperación/cambio de contraseña, listas, filtros,
    formularios, cuestionarios, guardado automático, errores,
    vencimiento, envío, confirmaciones, paneles y administración deben
    ser accesibles.
-   Lectura de preguntas por voz integrada: manual, nunca automática. La
    persona decide cuándo escuchar.
-   Web Speech API puede ser una mejora opcional, no reemplaza NVDA,
    JAWS, VoiceOver u otro lector externo. No presupongas que existe una
    voz `es-MX`.
-   Evita que la voz integrada y el lector de pantalla hablen
    simultáneamente; proporciona controles y preferencias.
-   No crees atajos globales que interfieran con lectores de pantalla.
-   El estado de guardado debe anunciarse cuando sea relevante, sin
    interrumpir cada interacción.
-   El cronómetro visual no debe mostrarse a usuarios que hayan elegido
    el modo sin cronómetro por accesibilidad.

Incluye pruebas manuales documentadas con teclado y al menos
NVDA/Firefox o NVDA/Chrome; cuando sea posible, VoiceOver/Safari. No
declares cumplimiento WCAG sin auditoría suficiente.

## 7. Seguridad y privacidad

-   Hash de contraseñas con Argon2id; nunca guardar contraseñas en texto
    plano ni devolver hashes.
-   Sesiones revocables, logout, expiración y protección contra fuerza
    bruta/rate limiting.
-   Cookies de sesión `HttpOnly`, `SameSite`; `Secure` cuando se use
    HTTPS. Si se usa cookie en HTTP LAN, documenta claramente el riesgo
    y configura protección CSRF apropiada.
-   Validación del lado servidor de toda entrada.
-   Consultas SQL parametrizadas.
-   Autorización RBAC y ownership en cada endpoint.
-   Auditoría de acciones administrativas, creación/publicación de
    encuestas, asignaciones, cambios de permisos y eventos relevantes.
-   No registrar contraseñas, tokens ni contenido sensible innecesario
    en logs.
-   Cuentas creadas por registradores solo pueden recibir rol
    `respondent`; nunca permitir que el registrador se asigne permisos
    privilegiados.
-   Considera contraseña temporal y cambio en primer inicio de sesión.
-   Minimiza los datos personales y restringe su visibilidad.
-   No expongas el puerto a Internet por defecto.
-   Incluye instrucciones para firewall de Windows y uso en LAN, sin
    intentar modificar reglas del sistema sin autorización explícita.

## 8. Modelo de datos sugerido

Diseña y documenta un esquema normalizado que incluya, como mínimo: -
`users` - `roles` - `user_roles` (o una solución equivalente si
justificas que cada usuario tiene un único rol) - `surveys` -
`survey_versions` - `questions` - `question_options` -
`survey_assignments` - `assignment_history` - `responses` -
`response_answers` - `response_answer_options` (si hay preguntas de
selección múltiple) - `user_sessions` - `audit_logs`

Incluye claves foráneas, índices, restricciones, timestamps y
migraciones versionadas. Usa SQLite con claves foráneas activadas
(`PRAGMA foreign_keys = ON`) en cada conexión/pool según corresponda.
Usa transacciones para operaciones que deban ser atómicas.

Los estados deben tener nombres y transiciones documentadas. No mezcles
el estado de encuesta (borrador/publicada/cerrada) con el estado de
asignación (pendiente/en progreso/completada/vencida).

## 9. API orientativa

Diseña rutas REST coherentes; como referencia: -
`POST /api/auth/login` - `POST /api/auth/logout` - `GET /api/auth/me` -
`GET /api/users` y `POST /api/users` (administrador) -
`POST /api/respondents` (registrador; crea solo respondedor) -
`GET /api/respondents` (filtrado por autorización) -
`GET /api/surveys` - `POST /api/surveys` - `GET /api/surveys/:id` -
`PUT /api/surveys/:id` (respetando ownership y versionado) -
`POST /api/surveys/:id/publish` - `POST /api/surveys/:id/assignments` -
`GET /api/my/assignments` - `GET /api/assignments/:id` -
`PUT /api/assignments/:id/answers/:question_id` (guardado automático) -
`POST /api/assignments/:id/submit` - `GET /api/admin/responses` (solo
administrador) - `GET /api/health`

Ajusta nombres y métodos si existe una razón técnica. No implementes
rutas que filtren resultados para registradores mientras la regla
vigente sea `results=admin`.

## 10. Arquitectura y estructura sugerida

Adapta al repositorio existente. Si está vacío, una estructura
posible: - `frontend/`: aplicación Angular. - `backend/`: crate Rust. -
`backend/src/routes`, `handlers`, `services`, `models`, `database`,
`middleware`. - `backend/migrations/`: migraciones SQLx. - `data/`: base
de datos externa, ignorada por Git. - `docs/`: arquitectura,
instalación, despliegue LAN, accesibilidad y decisiones.

El ejecutable Rust debe servir todos los archivos compilados de Angular,
incluyendo assets, MIME types, caché razonable y fallback SPA. No
embebas solamente `index.html`. La ruta de la base de datos debe ser
configurable y resolverse de forma robusta respecto al ejecutable o a
una configuración explícita, no respecto al directorio de trabajo
accidental.

## 11. Forma de trabajo para OpenCode

Trabaja por fases pequeñas y verificables: 1. Inspección del repositorio
y propuesta de arquitectura. 2. Documento de decisiones y modelo de
datos; identifica ambigüedades antes de fijar restricciones. 3. Scaffold
de Angular y Rust. 4. Migraciones SQLite y capa de acceso a datos. 5.
Autenticación, sesiones y autorización. 6. CRUD de encuestas y
versionado. 7. Respondedores, asignaciones y visibilidad. 8.
Cuestionario con guardado automático y vencimiento. 9. Paneles y
resultados administrativos. 10. Accesibilidad y pruebas. 11. Compilación
portable, empaquetado y documentación LAN.

Para cada fase: - Explica brevemente qué vas a hacer. - Implementa una
porción coherente. - Ejecuta formatter, linter, compilación y pruebas
disponibles. - Corrige errores antes de avanzar. - Añade pruebas para
reglas de permisos, horarios y persistencia. - Resume archivos
cambiados, decisiones y comandos ejecutados. - No simules que una prueba
se ejecutó si no la ejecutaste. - No dejes TODOs críticos ocultos ni
implementaciones de seguridad ficticias. - Si falta una decisión de
negocio que cambie el esquema o la seguridad, pregunta antes de
asumirla. - No generes todo el proyecto en un único bloque enorme sin
validar cada fase.

## 12. Entregables

Al completar las fases, el repositorio debe incluir: - Código fuente
Angular y Rust. - Migraciones SQLite. - Pruebas unitarias e
integración. - `README.md` con compilación, ejecución desde USB,
configuración de puerto y base de datos, acceso desde otros equipos y
solución de problemas. - Documentación de seguridad y límites de
despliegue HTTP/HTTPS. - Guía de pruebas de accesibilidad. - Comando o
script reproducible para compilar Angular y generar el ejecutable
final. - El ejecutable final debe ser autocontenido respecto al
frontend, pero la base de datos permanece externa y persistente.

Empieza inspeccionando el repositorio. No inventes funcionalidades ya
implementadas. Señala primero cualquier ambigüedad crítica que impida
definir correctamente el esquema.
