//! The console: one binary, several processes (ADR 0008). With no subcommand the
//! binary serves HTTP; with one it runs that command and exits —
//! `key:generate` (full-stack only), `migrate`, `db:seed`, `user:token`, the
//! `outbox:*` commands, `queue:work` and `schedule:work`, with the Laravel for Rust
//! reference's names and arguments, so the same operations runbook works on either
//! framework. `list` prints the help, as `laravel list` does.

mod api_tokens;
// cleanstack:web:start
mod key_generate;
// cleanstack:web:end
mod outbox;
pub mod schedule;

use std::future::Future;

use clap::{CommandFactory, Parser, Subcommand};
use infrastructure::mail::Mailer;
use infrastructure::queue::{JobContext, with_queue};
use infrastructure::shared::Database;
use uuid::Uuid;

use crate::config::Config;
use crate::seeders;

/// The application binary: serve HTTP, or run one console command.
#[derive(Debug, Parser)]
#[command(
    about = "Serve HTTP with no command, or run a console command",
    long_about = "One binary, several processes. With no command it serves HTTP; \
                  `queue:work` runs the job worker, `schedule:work` the scheduler, \
                  and the rest run once and exit."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The console commands. Names with a colon are the reference's, spelled out.
#[derive(Debug, Subcommand)]
pub enum Command {
    // cleanstack:web:start
    /// Generate a new APP_KEY and write it to .env
    #[command(name = "key:generate")]
    KeyGenerate,
    // cleanstack:web:end
    /// Run the database migrations
    Migrate {
        /// Run without asking, as a deploy does; accepted for the reference's sake,
        /// this console never prompts
        #[arg(long)]
        force: bool,
    },
    /// Roll back the last migrations
    #[command(name = "migrate:rollback")]
    MigrateRollback {
        /// How many migrations to roll back
        #[arg(long, default_value_t = 1)]
        step: u32,
    },
    /// Seed the database with demo users and the admin (local development only)
    #[command(name = "db:seed")]
    DbSeed,
    /// Generate a new API token for a user, replacing any previous one
    #[command(name = "user:token")]
    UserToken {
        /// The email of the user who receives the token
        email: String,
    },
    /// Deliver outbox messages that are still pending
    #[command(name = "outbox:relay")]
    OutboxRelay {
        /// The most messages to deliver in this run
        #[arg(long, default_value_t = 500)]
        limit: u64,
    },
    /// Put outbox messages set aside after too many failed deliveries back in line
    #[command(name = "outbox:retry")]
    OutboxRetry {
        /// Only this message, by id; every set-aside message when omitted
        #[arg(long)]
        id: Option<Uuid>,
    },
    /// Delete delivered outbox messages older than --days
    #[command(name = "outbox:prune")]
    OutboxPrune {
        /// Keep the last this many days. Keep it longer than a message can be redelivered
        #[arg(long, default_value_t = 7)]
        days: i64,
    },
    /// Run the queue worker until stopped (SIGTERM or SIGINT)
    #[command(name = "queue:work")]
    QueueWork,
    /// Run the scheduler until stopped (SIGTERM or SIGINT)
    #[command(name = "schedule:work")]
    ScheduleWork,
    /// List the available commands
    List,
}

/// What a console command produced: its exit code and what to print where. Commands
/// return this instead of printing, so tests assert on the exact words and code an
/// operator gets, and `main` is the only place that writes to the terminal.
#[derive(Debug, PartialEq, Eq)]
pub struct Outcome {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    fn line(text: String) -> Self {
        Self {
            code: 0,
            stdout: format!("{text}\n"),
            stderr: String::new(),
        }
    }

    fn lines(lines: impl IntoIterator<Item = String>) -> Self {
        Self {
            code: 0,
            stdout: lines.into_iter().map(|line| format!("{line}\n")).collect(),
            stderr: String::new(),
        }
    }

    fn error(text: String) -> Self {
        Self {
            code: 1,
            stdout: String::new(),
            stderr: format!("{text}\n"),
        }
    }
}

/// Runs one console command. `queue:work` and `schedule:work` run until SIGTERM or
/// SIGINT; the rest run once.
pub async fn execute(config: &Config, command: Command) -> Outcome {
    match command {
        Command::List => Outcome {
            code: 0,
            stdout: Cli::command().render_long_help().to_string(),
            stderr: String::new(),
        },
        // cleanstack:web:start
        Command::KeyGenerate => key_generate::generate(),
        // cleanstack:web:end
        Command::QueueWork => work_queue(config, shutdown_signal()).await,
        Command::ScheduleWork => work_schedule(config, shutdown_signal()).await,
        command => {
            let db = match database(config).await {
                Ok(db) => db,
                Err(outcome) => return outcome,
            };
            match command {
                Command::Migrate { .. } => match migration::migrate(&db).await {
                    Ok(()) => Outcome::line("Migrations applied.".to_owned()),
                    Err(error) => Outcome::error(format!("Migrations failed: {error}")),
                },
                Command::MigrateRollback { step } => match migration::rollback(&db, step).await {
                    Ok(()) => Outcome::line(format!("Rolled back {step} migration(s).")),
                    Err(error) => Outcome::error(format!("Rollback failed: {error}")),
                },
                Command::DbSeed => match seeders::database(&db).await {
                    Ok(report) => Outcome::line(report.describe()),
                    Err(error) => Outcome::error(format!("Seeding failed: {error}")),
                },
                Command::UserToken { email } => api_tokens::issue(&db, &email).await,
                Command::OutboxRelay { limit } => outbox::relay(config, &db, limit).await,
                Command::OutboxRetry { id } => outbox::retry(config, &db, id).await,
                Command::OutboxPrune { days } => outbox::prune(&db, days).await,
                // cleanstack:web:start api=console_unreachable
                Command::KeyGenerate | Command::QueueWork | Command::ScheduleWork | Command::List => {
                    // cleanstack:web:end
                    unreachable!("the commands that need no database returned above")
                }
            }
        }
    }
}

/// The database a console command needs, or the outcome that says why there is none.
/// Unlike the web server, which serves health without one, a command that cannot
/// reach its database has nothing to do but fail clearly.
async fn database(config: &Config) -> Result<Database, Outcome> {
    let Some(url) = &config.database_url else {
        return Err(Outcome::error(
            "DATABASE_URL is not set: this command needs a PostgreSQL database. \
             Copy .env.example to .env and set it."
                .to_owned(),
        ));
    };
    Database::connect(url)
        .await
        .map_err(|error| Outcome::error(format!("Connecting to the database failed: {error}")))
}

/// `queue:work`: execute jobs until `shutdown` resolves, finishing the job in hand.
/// Split from `execute` so a test can stop the worker without a signal.
pub async fn work_queue(config: &Config, shutdown: impl Future<Output = ()> + Send + 'static) -> Outcome {
    let db = match database(config).await {
        Ok(db) => db,
        Err(outcome) => return outcome,
    };
    let queue = match config.queue().await {
        Ok(queue) => queue,
        Err(error) => return Outcome::error(error),
    };
    let mailer = match Mailer::from_config(&config.mail) {
        Ok(mailer) => mailer,
        Err(error) => return Outcome::error(error.to_string()),
    };
    // The worker runs the relay, so it carries the broadcaster delivery
    // publishes through, built from this process's configuration.
    let broadcaster = match config.broadcaster().await {
        Ok(broadcaster) => broadcaster,
        Err(error) => return Outcome::error(error),
    };
    if queue.connection() == "memory" {
        tracing::warn!(
            "QUEUE_CONNECTION=memory: this worker only sees jobs dispatched in its own \
             process, which no other process can do; use redis outside tests"
        );
    }
    tracing::info!(
        connection = queue.connection(),
        mailer = config.mail.mailer,
        broadcast = broadcaster.connection(),
        "queue worker started"
    );
    let context = JobContext {
        db,
        mailer,
        app_name: config.name.clone(),
        queue: queue.clone(),
        broadcaster,
    };
    match with_queue(queue.clone(), infrastructure::queue::work(queue, context, shutdown)).await {
        Ok(()) => Outcome::line("Queue worker stopped.".to_owned()),
        Err(error) => Outcome::error(error.to_string()),
    }
}

/// `schedule:work`: relay every minute and prune daily until `shutdown` resolves.
pub async fn work_schedule(config: &Config, shutdown: impl Future<Output = ()> + Send) -> Outcome {
    let db = match database(config).await {
        Ok(db) => db,
        Err(outcome) => return outcome,
    };
    let queue = match config.queue().await {
        Ok(queue) => queue,
        Err(error) => return Outcome::error(error),
    };
    // The scheduler runs the relay, so it carries the broadcaster delivery
    // publishes through, built from this process's configuration.
    let broadcaster = match config.broadcaster().await {
        Ok(broadcaster) => broadcaster,
        Err(error) => return Outcome::error(error),
    };
    schedule::work(db, queue, broadcaster, shutdown).await;
    Outcome::line("Scheduler stopped.".to_owned())
}

/// SIGTERM or SIGINT, whichever stops the process first: how a container runtime
/// and a developer both ask a long-running command to finish.
pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate()).expect("the SIGTERM handler installs");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
