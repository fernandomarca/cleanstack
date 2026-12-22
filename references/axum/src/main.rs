//! One binary, several processes (ADR 0008): with no subcommand it serves HTTP;
//! with one it runs the console command — `key:generate` (full-stack only), `migrate`,
//! `db:seed`, `user:token`, the `outbox:*` commands, `queue:work`, `schedule:work` — and
//! exits with its code.
//! The container image is the same binary; the command picks the process.

use std::io::Write;
use std::net::SocketAddr;
use std::process::ExitCode;

use app::config::Config;
use app::console::{self, Cli};
use app::{AppState, router};
use clap::Parser;

#[tokio::main]
async fn main() -> ExitCode {
    // Parse first: `--help` and a mistyped command answer without touching the
    // environment, and clap exits with its own codes (0 for help, 2 for misuse).
    let cli = Cli::parse();

    // SQLx logs every statement at `info`; the console's own output (a token, a
    // count) must stay readable, so the default filter quiets it. `RUST_LOG`
    // overrides, as usual.
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,sqlx=warn".into()),
        )
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    match cli.command {
        Some(command) => {
            let outcome = console::execute(&config, command).await;
            print!("{}", outcome.stdout);
            eprint!("{}", outcome.stderr);
            let _ = std::io::stdout().flush();
            ExitCode::from(u8::try_from(outcome.code).unwrap_or(1))
        }
        None => match serve(&config).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        },
    }
}

async fn serve(config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState::connect(config).await;
    let listener = tokio::net::TcpListener::bind(config.addr).await?;
    tracing::info!(name = %config.name, addr = %config.addr, "listening");
    // The peer address feeds the token lockout's per-IP count.
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(console::shutdown_signal())
    .await?;
    Ok(())
}
