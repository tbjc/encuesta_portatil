mod audit;
mod auth;
mod bootstrap;
mod config;
mod db;
mod error;
mod routes;
mod state;
mod static_assets;

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::Context;

use crate::auth::limiter::LoginLimiter;
use crate::state::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("create-admin") {
        return bootstrap::create_admin(&args[1..]).await;
    }

    let config = config::Config::load_from(args)?;
    if let Some(dir) = config.db_path.parent() {
        std::fs::create_dir_all(dir)
            .with_context(|| format!("no se pudo crear el directorio {}", dir.display()))?;
    }

    let pool = db::connect(&config.db_path).await?;
    db::migrate(&pool).await?;

    let state = AppState {
        pool,
        limiter: Arc::new(LoginLimiter::default()),
    };
    let app = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .with_context(|| format!("no se pudo escuchar en {}", config.bind))?;
    tracing::info!(
        bind = %config.bind,
        db = %config.db_path.display(),
        tz = %config.timezone,
        "servidor iniciado"
    );

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("no se pudo instalar el manejador de Ctrl+C");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("no se pudo instalar el manejador de SIGTERM")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("deteniendo servidor");
}
