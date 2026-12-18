//! The web server. Other processes (queue worker, scheduler, console) join this binary in
//! later phases of ADR 0008, as subcommands.

use app::config::Config;
use app::{AppState, router};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    let config = Config::from_env()?;
    let state = AppState::connect(&config).await;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    tracing::info!(name = %config.name, addr = %config.addr, "listening");
    axum::serve(listener, router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
