use axum::{
    Json,
    extract::Request,
    http::{Method, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use serde_json::json;

/// Rechaza métodos mutantes cuyo `Origin` no coincide con `Host`.
/// `SameSite=Strict` ya bloquea el envío de la cookie entre sitios; esto es una
/// segunda barrera. Sin cabecera `Origin` (clientes no navegador) se permite.
pub async fn check_origin(request: Request, next: Next) -> Response {
    if is_mutating(request.method()) {
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        {
            let host = request
                .headers()
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            if origin_authority(origin) != Some(host) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "error": "invalid_origin",
                        "message": "Origen no permitido"
                    })),
                )
                    .into_response();
            }
        }
    }

    next.run(request).await
}

fn is_mutating(method: &Method) -> bool {
    matches!(
        *method,
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    )
}

fn origin_authority(origin: &str) -> Option<&str> {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_origin_authority() {
        assert_eq!(
            origin_authority("http://127.0.0.1:8080"),
            Some("127.0.0.1:8080")
        );
        assert_eq!(
            origin_authority("https://example.test"),
            Some("example.test")
        );
        assert_eq!(origin_authority("null"), None);
    }

    #[test]
    fn detects_mutating_methods() {
        assert!(is_mutating(&Method::POST));
        assert!(is_mutating(&Method::PATCH));
        assert!(!is_mutating(&Method::GET));
    }
}
