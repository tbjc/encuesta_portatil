# AGENTS.md --- Instrucciones para agentes de código

## Misión

Construir y mantener un sistema portátil de encuestas con Angular,
Rust/Axum/Tokio y SQLite/SQLx. El backend se distribuye como un único
ejecutable que sirve el frontend Angular embebido y expone una API para
equipos de la misma red local. La base de datos permanece externa al
ejecutable para conservar información entre actualizaciones.

Estas instrucciones aplican a todo el repositorio. Si un subdirectorio
contiene otro `AGENTS.md`, respeta también sus instrucciones
específicas.

## Antes de trabajar

1.  Inspecciona la estructura, archivos existentes, dependencias y
    estado de Git.
2.  Lee `README.md`, documentación y migraciones existentes antes de
    proponer cambios.
3.  No reemplaces ni elimines código existente sin explicar por qué.
4.  Presenta un plan breve para tareas grandes.
5.  Identifica decisiones de negocio no resueltas antes de fijar el
    esquema.

## Stack y principios

-   Frontend: Angular + TypeScript.
-   Backend: Rust + Tokio + Axum.
-   Base de datos: SQLite + SQLx.
-   Hash de contraseñas: Argon2id.
-   Frontend compilado y embebido en el ejecutable Rust con `rust-embed`
    o solución mantenida equivalente.
-   Servidor LAN: bind configurable, por defecto `0.0.0.0:8080`.
-   Base de datos externa, por defecto `data/encuestas.db`.
-   No dependas del directorio de trabajo desde el que se inicia el
    ejecutable para localizar los datos; usa configuración/ruta bien
    definida.
-   Código modular, tipado, testeable y con errores explícitos.
-   SQL parametrizado y migraciones versionadas.
-   Mantén dependencias actualizadas y evita añadir crates/npm packages
    sin justificación.

## Reglas de negocio obligatorias

### Roles

**Administrador** - Ve y administra todas las encuestas, usuarios,
asignaciones y resultados. - Es el único que puede consultar el
contenido de respuestas y resultados globales.

**Registrador** - Ve las encuestas creadas por administradores y las
creadas por él mismo. - No ve encuestas creadas por otros
registradores. - Puede crear encuestas y editar las propias, sujeto a
versionado. - Puede asignar encuestas visibles a respondedores y
registrar respondedores nuevos. - Solo ve el seguimiento de asignaciones
que él creó. - No administra usuarios privilegiados y no consulta el
contenido de respuestas.

**Respondedor** - Ve únicamente sus asignaciones. - Responde las
encuestas asignadas que estén vigentes. - No consulta datos de otros
respondedores.

### Propiedad y autorización

-   `surveys.created_by` representa al creador de la encuesta.
-   `survey_assignments.assigned_by` representa al registrador que
    realizó la asignación.
-   La propiedad de la encuesta no equivale a la propiedad de la
    asignación.
-   Un registrador puede asignar una encuesta creada por el
    administrador; cada registrador mantiene separada su gestión de
    asignaciones.
-   El administrador puede ver todo.
-   Obtén identidad y roles desde la sesión autenticada. Nunca confíes
    en IDs o roles enviados por Angular.
-   Aplica autorización en el backend en cada operación y para cada
    recurso.
-   Ocultar un botón en el frontend no es control de seguridad.

### Horarios y cierre

-   Cada encuesta tiene `start_at` y `end_at`; validar
    `end_at > start_at`.
-   Guardar instantes en UTC y convertir para presentación según zona
    horaria documentada/configurable.
-   No permitir responder antes del inicio ni después del final.
-   El backend usa su propio reloj como autoridad.
-   Cada escritura de respuesta debe validar que el plazo siga abierto.
-   Al vencer, no aceptar nuevas respuestas ni cambios.
-   Preservar respuestas que fueron confirmadas por el servidor antes
    del vencimiento.
-   Si una asignación no fue completada al vencer, puede pasar a
    `expired`; una completada conserva `completed`.
-   No depender de un job en segundo plano para hacer cumplir el
    vencimiento.

### Cronómetro

-   Mostrar cronómetro visual a usuarios que no hayan elegido el modo
    accesible sin cronómetro.
-   Ocultar el cronómetro a usuarios que seleccionen esa preferencia.
-   No inferir discapacidad ni solicitar diagnósticos.
-   No anunciar cada segundo mediante lectores de pantalla.
-   El cronómetro no concede tiempo: el backend decide si una escritura
    está dentro del plazo.

### Guardado automático

-   Guardar cada respuesta inmediatamente al contestarla o modificarla.
-   Persistir progreso parcial; no exigir completar el cuestionario.
-   Confirmar al frontend solo después de persistir correctamente.
-   Actualizar respuestas antes del vencimiento.
-   Gestionar reintentos, idempotencia, desconexión y conflictos.
-   Los cambios locales pendientes no deben confundirse con respuestas
    guardadas en el servidor.
-   Al reconectar después del vencimiento, no aceptar ni sincronizar
    cambios fuera de plazo.
-   Usar transacciones cuando corresponda.


## Regla definitiva de intentos y reasignaciones

- Un respondedor puede completar una sola vez cada asignación de una encuesta.
- Si un registrador vuelve a asignar la misma encuesta al mismo respondedor, se crea una nueva asignación y un nuevo intento independiente.
- Cada nuevo intento comienza desde cero, sin copiar respuestas anteriores.
- Las respuestas de intentos anteriores se conservan permanentemente y no se sobrescriben ni eliminan al reasignar.
- Cada respuesta debe estar vinculada a su `assignment_id` y a la versión concreta de la encuesta.
- Debe existir una relación de como máximo una respuesta principal por asignación (`UNIQUE(assignment_id)` en responses, si el modelo utiliza una respuesta principal por intento).
- Las respuestas parciales y los estados de vencimiento también pertenecen a su asignación.
- El administrador puede consultar el historial de todos los intentos.
- El registrador solo puede consultar el seguimiento de las asignaciones que él realizó, sin acceder al contenido de las respuestas.
- El respondedor solo puede consultar sus propios intentos e historial permitido.
- Una nueva asignación no debe reactivar ni modificar una asignación anterior.


### Versionado e intentos

-   Las encuestas publicadas no deben cambiar retroactivamente el
    significado de respuestas existentes.
-   Las respuestas deben asociarse a la versión contestada.
-   Existe la intención de un solo intento por respondedor, pero falta
    decidir el ámbito exacto cuando varios registradores asignan una
    misma encuesta del administrador.
-   **No fijes una restricción única definitiva** hasta aclarar si es
    una respuesta por `survey_version + respondent_id` globalmente o por
    asignación/campaña/registrador.
-   No uses `UNIQUE(survey_id, respondent_id)` sin resolver esa regla.

## Accesibilidad

La accesibilidad es un requisito funcional, no una mejora opcional.
Objetivo: que una persona ciega pueda completar todo el flujo sin ayuda.

-   Seguir WCAG 2.2 AA como referencia.
-   HTML semántico y controles nativos.
-   Etiquetas, instrucciones, `fieldset`, `legend` y errores asociados.
-   Navegación completa por teclado, foco visible y orden lógico.
-   No depender solo de color, iconos, hover o mouse.
-   Anunciar estados importantes con `aria-live` sin saturar.
-   Gestionar el foco tras navegación, errores, cambios de paso y
    confirmaciones.
-   Preguntas leídas por voz integrada solo bajo petición manual del
    usuario.
-   Web Speech API es opcional y no sustituye lectores de pantalla
    externos.
-   No asumir que existe voz `es-MX`.
-   Evitar solapamiento de voz integrada con NVDA/JAWS/VoiceOver.
-   El guardado automático debe tener un estado comprensible y
    accesible.
-   Probar login, formularios, asignaciones, cuestionarios, vencimiento,
    errores y confirmación con teclado y lectores de pantalla reales
    cuando sea posible.
-   No declarar cumplimiento formal sin pruebas suficientes.

## Seguridad

-   Nunca almacenar contraseñas en texto plano.
-   Argon2id para hashes; nunca devolver hashes al cliente.
-   Sesiones revocables y expirables; logout.
-   Mitigar fuerza bruta y CSRF según el método de autenticación.
-   Cookies `HttpOnly`, `SameSite`; `Secure` bajo HTTPS.
-   Documentar claramente que HTTP en LAN no cifra credenciales ni
    tráfico.
-   Validar entradas en servidor.
-   SQL parametrizado.
-   No registrar secretos, contraseñas, tokens ni datos personales
    innecesarios.
-   Cuentas creadas por registradores reciben únicamente rol
    `respondent`.
-   Auditoría para cambios de permisos, administración, publicación,
    asignaciones y acciones relevantes.
-   No abrir el servicio a Internet por defecto.
-   No modificar firewall ni configuración del sistema anfitrión sin
    autorización explícita.

## Base de datos y migraciones

-   Activar claves foráneas de SQLite en cada conexión apropiadamente
    (`PRAGMA foreign_keys = ON`).
-   Usar migraciones versionadas; no modificar migraciones ya aplicadas
    en entornos con datos.
-   Añadir índices para filtros de autorización, asignaciones y
    respuestas.
-   Usar claves foráneas y restricciones para proteger integridad.
-   Separar estado de encuesta, estado de asignación y estado de
    respuesta.
-   La base de datos debe sobrevivir a la sustitución/actualización del
    ejecutable.
-   Realizar operaciones multi-tabla en transacciones.

Tablas orientativas: `users`, `roles`, `user_roles`, `surveys`,
`survey_versions`, `questions`, `question_options`,
`survey_assignments`, `assignment_history`, `responses`,
`response_answers`, `response_answer_options`, `user_sessions`,
`audit_logs`.

## Frontend y empaquetado

-   Servir todos los assets Angular compilados desde el ejecutable: JS,
    CSS, fuentes, imágenes y otros recursos.
-   Configurar MIME types, caché adecuada y fallback SPA.
-   No limitarse a incluir `index.html`.
-   La API debe tener prefijo claro, por ejemplo `/api`.
-   Evitar rutas SPA que intercepten endpoints API.
-   Mantener configurable host/puerto y ruta de base de datos.
-   El cliente remoto solo requiere navegador.
-   Documentar que la computadora anfitriona debe estar encendida y
    conectada a la LAN.
-   Documentar configuración de firewall para permitir el puerto
    elegido.

## Calidad y flujo de trabajo

Para cada cambio: 1. Explica brevemente el objetivo. 2. Haz cambios
pequeños y coherentes. 3. Ejecuta formatter, linter, compilación y
pruebas pertinentes. 4. Corrige fallos antes de continuar. 5. Añade
pruebas de regresión para permisos, visibilidad, horarios, guardado y
persistencia. 6. Informa qué comandos ejecutaste y sus resultados
reales. 7. Resume archivos modificados y decisiones pendientes.

No: - Inventes resultados de pruebas. - Dejes seguridad como TODO o stub
presentado como funcional. - Confíes en validaciones solo del
frontend. - Hagas refactors masivos no relacionados con la tarea. -
Elimines datos o bases existentes sin confirmación. - Cambies reglas de
negocio sin explicarlo. - Introduzcas dependencias innecesarias. -
Afirmes que el sistema es seguro para Internet pública sin una
evaluación y despliegue apropiados.

## Pruebas mínimas que deben existir

-   Administrador puede ver todas las encuestas.
-   Registrador ve encuestas del administrador y las propias, pero no
    las de otros registradores.
-   Registrador no ve contenido de respuestas.
-   Registrador solo ve seguimiento de sus propias asignaciones.
-   Respondedor solo ve asignaciones propias.
-   Respuesta anterior a `start_at` rechazada.
-   Respuesta antes de `end_at` aceptada si el usuario está autorizado.
-   Respuesta después de `end_at` rechazada.
-   Las respuestas confirmadas antes del vencimiento permanecen
    guardadas.
-   Guardado automático crea/actualiza respuesta sin botón manual.
-   Reintentos no duplican respuestas.
-   La desconexión no muestra falsamente un guardado confirmado.
-   La versión histórica de una encuesta no cambia al editar una versión
    nueva.
-   Cuentas creadas por registradores no obtienen permisos
    privilegiados.

## Entrega y documentación

Mantén actualizado: - `README.md`: requisitos, desarrollo, build,
ejecución desde USB, configuración, acceso LAN y solución de
problemas. - Documentación de arquitectura y modelo de datos. -
Documentación de seguridad y limitaciones HTTP/HTTPS. - Guía de pruebas
de accesibilidad. - Instrucciones reproducibles para compilar Angular y
generar el ejecutable autocontenido. - `.gitignore` para base de datos,
secretos, builds y archivos locales.

## Comunicación

Responde en español salvo que el usuario solicite otro idioma. Sé
explícito sobre incertidumbres. Cuando una decisión pendiente cambie el
modelo de datos, la seguridad o la experiencia del usuario, pregunta
antes de implementarla. Prioriza siempre la integridad de datos, la
autorización del backend, el guardado fiable y la accesibilidad.
