# Decisiones de arquitectura

Registro de decisiones de fases 1–2. Cada decisión es revisable; las marcadas como
«confirmar» requieren validación del usuario antes de fases posteriores.

## ADR-001 — Intento por asignación

**Decisión:** una respuesta principal por asignación (`UNIQUE(responses.assignment_id)`).
Reasignar la misma encuesta al mismo respondedor crea una asignación nueva con
`attempt_number` incrementado; el intento anterior se conserva intacto.
No existe `UNIQUE(survey_id, respondent_id)`.
**Motivo:** la «Regla definitiva de intentos y reasignaciones» lo establece y permite
que varios registradores asignen la misma encuesta del administrador sin colisión.
**Consecuencia:** intentos y reportes se numeran y muestran por asignación.

## ADR-002 — Registrador puede ver/exportar contenido en su ámbito

**Decisión:** el registrador accede al contenido de respuestas de encuestas creadas por
el administrador y de las suyas propias, limitado a los intentos que él asignó.
El administrador ve todo. El respondedor solo ve lo propio.
**Motivo:** la sección de informes (instrucción más reciente y explícita) prevalece sobre
la regla general de «no ve contenido». Limitar a sus propios intentos protege los datos
de respondedores de otros registradores.
**Confirmado por el usuario:** el registrador solo ve los intentos de sus propios
respondedores, es decir, las asignaciones donde `assigned_by = registrador`, sin importar
quién creó la encuesta ni quién creó la cuenta del respondedor.
**Consecuencia:** resultados y XLSX se filtran por `assigned_by`; el administrador no
tiene ese filtro.

## ADR-003 — Versionado por copia inmutable

**Decisión:** cada encuesta tiene versiones. Publicar congela la versión; editar contenido
de una publicada crea un borrador nuevo (copia) que debe publicarse. Las versiones
publicadas anteriores se conservan. Solo un borrador por encuesta.
**Motivo:** no alterar el significado de respuestas históricas; evitar mutaciones peligrosas.
**Consecuencia:** cambiar una coma exige nueva versión y nueva publicación. Aceptable
para el volumen esperado; simplifica la integridad.

## ADR-004 — Login con usuario, sin correo

**Decisión:** identificador `username` único, sin email.
**Motivo:** menos datos personales, sin dependencia de correo. Confirmado por el usuario.

## ADR-005 — UTC en almacenamiento, México en presentación

**Decisión:** guardar UTC; presentar con `America/Mexico_City` configurable.
**Motivo:** evitar ambigüedad de zona y DST; el usuario lo confirmó.

## ADR-006 — Sesiones con cookie opaca y hash en BD

**Decisión:** token aleatorio en cookie `HttpOnly`, `SameSite=Strict`; en BD solo SHA-256.
Expiración absoluta 12 h. `Secure` solo bajo HTTPS. Validación de `Origin`/`Host` en
métodos mutantes como protección CSRF adicional.
**Motivo:** sesiones revocables sin almacenar tokens utilizables en la BD.
**Limitación:** HTTP LAN no cifra el tráfico; documentado. Para producción real, HTTPS
mediante proxy.

## ADR-007 — Rate limiting en memoria

**Decisión:** 5 fallos por IP/usuario en 15 min, bloqueo 15 min; contador en memoria.
**Motivo:** suficiente para fuerza bruta casual en LAN; evita tabla y limpieza.
**Limitación:** se reinicia con el proceso. Reevaluar si se despliega fuera de LAN.

## ADR-008 — Guardado automático idempotente por pregunta

**Decisión:** `PUT /answers/:question_id` con el valor completo de la pregunta;
última escritura gana; el servidor devuelve `saved_at`. Sin botón de guardar.
**Motivo:** simple, reintentable y suficiente para un respondedor por asignación.
**Limitación:** dos pestañas del mismo usuario pueden sobrescribirse; el estado mostrado
siempre refleja la última confirmación del servidor.

## ADR-009 — Reloj del servidor y vencimiento perezoso

**Decisión:** toda escritura valida el reloj del servidor contra `min(end_at, closed_at)`.
El estado `expired` puede persistirse con un job opcional, pero la aplicación del plazo
no depende de él.
**Motivo:** cumplir el requisito de no depender de tareas de fondo.
**Consecuencia:** lecturas derivan el estado efectivo cuando hace falta.

## ADR-010 — Frontend embebido y BD externa

**Decisión:** `rust-embed` embebe el build completo de Angular; la BD se resuelve desde
la ruta del ejecutable (`<exe>/data/encuestas.db`) y es configurable.
**Motivo:** portabilidad en USB y persistencia entre actualizaciones.
**Consecuencia:** el binario se recompila al cambiar el frontend; la BD nunca viaja dentro.

## ADR-011 — Alta inicial de administrador por subcomando

**Decisión:** `encuestas-server create-admin` lee la contraseña por stdin.
**Motivo:** no existe registro público ni contraseña por defecto. Evita credenciales en
argumentos o en el repositorio.

## ADR-012 — XLSX con `rust_xlsxwriter`

**Decisión:** generación en Rust con `rust_xlsxwriter`; texto de usuario escrito siempre
como celda de texto y prefijado con `'` si inicia con `= + - @`.
**Motivo:** biblioteca mantenida, sin plantillas ni macros; neutraliza inyección de fórmulas.
**Consecuencia:** el reporte no recalcula nada; los valores se escriben estáticos.

## ADR-013 — Sin borrado de encuestas ni usuarios

**Decisión:** encuestas cerradas y usuarios se conservan; usuarios solo se desactivan.
**Motivo:** preservar historial, respuestas y auditoría.
**Consecuencia:** la administración usa cierre y desactivación, no eliminación.

## ADR-014 — Preferencia de cronómetro en el perfil

**Decisión:** `users.hide_countdown` (0 por defecto), modificable por el usuario.
**Motivo:** ocultar el cronómetro sin inferir discapacidad; el servidor sigue siendo la
autoridad temporal.
**Consecuencia:** la preferencia viaja entre equipos al iniciar sesión.

## ADR-015 — Alta de respondedores con contraseña temporal

**Decisión:** admin o registrador crean un respondedor con `username`, `display_name` y una
contraseña temporal. El servidor fuerza el rol `respondent` y `must_change_password = 1`.
**Motivo:** permite entregar credenciales en persona sin conceder roles privilegiados; el
respondedor debe cambiar la contraseña en su primer ingreso.
**Consecuencia:** la contraseña temporal nunca se escribe en auditoría ni en logs, y no se
devuelve en la respuesta de la API.

## Preguntas abiertas para fases posteriores

1. Confirmar ADR-002 (alcance exacto del registrador sobre intentos ajenos).
2. Política de retención de auditoría y datos personales (tiempo, purga).
3. ¿Notificar por algún medio el vencimiento o la publicación? No está pedido; no se implementará.
4. ¿Se requiere despliegue HTTPS integrado o basta documentar proxy inverso? Propuesta: documentar proxy.
5. ¿El envío final debe exigir preguntas obligatorias? Propuesta actual: sí, con opción de guardar parcial sin enviar.
