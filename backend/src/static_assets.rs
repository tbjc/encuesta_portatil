use axum::{
    body::Body,
    extract::Request,
    http::{Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "webdist/"]
struct Assets;

const INDEX: &str = "index.html";

/// Sirve el frontend compilado y hace fallback SPA para rutas de navegación.
/// Las rutas `/api/*` desconocidas conservan una respuesta JSON de error.
pub async fn serve(request: Request) -> Response {
    let path = request.uri().path();

    if path == "/api" || path.starts_with("/api/") {
        return (
            StatusCode::NOT_FOUND,
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"error":"not_found","message":"Ruta no encontrada"}"#,
        )
            .into_response();
    }

    if request.method() != Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let requested = path.trim_start_matches('/');
    let requested = if requested.is_empty() {
        INDEX
    } else {
        requested
    };
    let wants_html = request
        .headers()
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/html"));

    let (name, file) = match Assets::get(requested) {
        Some(file) => (requested.to_string(), file),
        None if wants_html => match Assets::get(INDEX) {
            Some(file) => (INDEX.to_string(), file),
            None => return not_built(),
        },
        None => return (StatusCode::NOT_FOUND, "No encontrado").into_response(),
    };

    let mime = mime_guess::from_path(&name).first_or_octet_stream();
    let mut content_type = mime.to_string();
    if content_type.starts_with("text/") {
        content_type.push_str("; charset=utf-8");
    }

    let cache = if name == INDEX {
        "no-cache"
    } else if is_hashed(&name) {
        "public, max-age=31536000, immutable"
    } else {
        "public, max-age=3600"
    };

    let mut response = Response::new(Body::from(file.data));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        content_type
            .parse()
            .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream")),
    );
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static(cache),
    );
    headers.insert(
        "x-content-type-options",
        header::HeaderValue::from_static("nosniff"),
    );
    response
}

fn not_built() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        "El frontend no está compilado. Ejecute scripts/build.ps1.",
    )
        .into_response()
}

/// Angular añade un hash al nombre de los assets de producción.
fn is_hashed(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(file);
    let Some((_, hash)) = stem.rsplit_once('-') else {
        return false;
    };
    hash.len() >= 8 && hash.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unknown_api_path_stays_json_404() {
        let request = Request::builder()
            .uri("/api/desconocida")
            .body(Body::empty())
            .unwrap();
        let response = serve(request).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    }

    #[test]
    fn detects_hashed_assets_but_not_plain_files() {
        assert!(is_hashed("main-72LJSNUT.js"));
        assert!(is_hashed("styles-BMSAZEYH.css"));
        assert!(is_hashed("chunk-ABCD1234.js"));
        assert!(!is_hashed("index.html"));
        assert!(!is_hashed("favicon.ico"));
        assert!(!is_hashed("app.js"));
        assert!(!is_hashed("carpeta/app-123.js"));
    }
}
