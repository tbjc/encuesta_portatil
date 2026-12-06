# Encuesta portátil

Sistema de encuestas para redes locales: backend en Rust (Axum + SQLite/SQLx) que expone una API y frontend Angular. La base de datos queda fuera del ejecutable para sobrevivir a las actualizaciones.

## Estado

- Backend fases 1–9: autenticación con sesiones, encuestas con versionado, respondedores y asignaciones por intento, cuestionario con guardado automático y vencimiento, resultados JSON y exportación XLSX.
- Frontend Angular: login, cambio obligatorio de contraseña, listado y panel de resultados para administrador/registrador, y listado de asignaciones con cuestionario, autoguardado, cronómetro opcional y envío para respondedores. Incluye creación/edición de encuestas, publicación/cierre y asignación de respondedores. Falta la UI para registrar respondedores nuevos (por ahora vía API).
- Empaquetado del frontend dentro del ejecutable: base implementada con `rust-embed` y `scripts/build.ps1`; quedan la guía LAN y las pruebas de instalación.

No es un sistema listo para producción ni para exponerse a Internet. Diseño y decisiones en [`docs/`](docs/).

## Requisitos

- Rust 1.85 o superior.
- Node.js 24 y npm 11 (solo para el frontend).
- Windows, Linux o macOS. El objetivo de despliegue es un ejecutable portable en Windows/LAN.

## Backend

```powershell
cd backend
cargo run -- --bind 127.0.0.1:8080 --db ../data/encuestas.db
```

Crear el primer administrador (la contraseña se pide por consola):

```powershell
cd backend
cargo run -- create-admin --username admin --db ../data/encuestas.db
```

Configuración por flags o variables de entorno:

| Opción | Flag | Variable | Defecto |
|---|---|---|---|
| Escucha | `--bind` | `ENCUESTAS_BIND` | `0.0.0.0:8080` |
| Base de datos | `--db` | `ENCUESTAS_DB_PATH` | `<dir del ejecutable>/data/encuestas.db` |
| Zona horaria | `--tz` | `ENCUESTAS_TZ` | `America/Mexico_City` |

## Frontend

```powershell
cd frontend
npm ci
npm run build
npx ng test --watch=false
```

El build queda en `frontend/dist/frontend/browser/`. Para copiarlo a `backend/webdist/` y compilar el ejecutable release:

```powershell
./scripts/build.ps1
```

`backend/webdist/README.md` se conserva para que un clon limpio pueda compilar; sin frontend copiado, la SPA responde 503.

## Pruebas

```powershell
cd backend
cargo test
cargo clippy --all-targets
cargo fmt --check
```

## Seguridad y alcance

- HTTP en LAN no cifra credenciales ni respuestas. Para redes no confiables, usar HTTPS mediante un proxy inverso y activar cookies `Secure`.
- No abrir el puerto a Internet por defecto.
- El servidor aplica autorización por recurso; ocultar botones en el frontend no es control de seguridad.
- Limitaciones y modelo de permisos en [`docs/modelo-datos.md`](docs/modelo-datos.md) y [`docs/arquitectura.md`](docs/arquitectura.md).

## Licencia

[MIT](LICENSE).
