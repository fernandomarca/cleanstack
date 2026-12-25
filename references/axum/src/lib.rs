//! The Axum edge (ADR 0008): configuration, the database connection, and the HTTP API
//! over the core — `core/domain` and `core/application`, identical to the Laravel for
//! Rust reference's, with their SeaORM adapters in `core/infrastructure`. Handlers are
//! thin: an `Authenticated` extractor resolves the bearer token — or, in a
//! full-stack project, the session cookie — to an `Actor`,
//! `Validated` checks the input, a use case from the composition root
//! (`src/use_cases/`) decides, and its output is serialized. The contract — routes,
//! statuses, error JSON, pagination, correlation id, OpenAPI at `/docs` — matches the
//! reference's, so clients cannot tell the frameworks apart. SeaORM types stay in the
//! infrastructure crate: the edge holds its `Database` handle and builds adapters
//! from it. The same binary runs the console (`src/console/`): migrations, seeding,
//! the queue worker and the scheduler are subcommands, as in the reference.

pub mod config;
pub mod console;
pub mod http;
pub mod routes;
#[path = "../database/seeders/mod.rs"]
pub mod seeders;
pub mod use_cases;

use std::sync::Arc;

use axum::Router;
// cleanstack:web:start
use axum::extract::OriginalUri;
// cleanstack:web:end
use axum::http::StatusCode;
use axum::middleware::{from_fn, from_fn_with_state};
// cleanstack:web:start
use axum::response::IntoResponse;
// cleanstack:web:end
// cleanstack:web:start
use axum::routing::get;
// cleanstack:web:end
use infrastructure::broadcast::Broadcaster;
use infrastructure::queue::Queue;
use infrastructure::shared::Database;
// cleanstack:web:start
use tower_sessions::Session;
// cleanstack:web:end

use crate::config::Config;
// cleanstack:web:start
use crate::http::actor::session_user;
// cleanstack:web:end
use crate::http::errors::HttpError;
use crate::http::guards::CredentialLockout;
// cleanstack:web:start
use crate::http::inertia::Inertia;
// cleanstack:web:end
use crate::http::middleware;

/// What every handler may reach: the configuration, the database and the queue
/// when they are configured, the broadcaster realtime goes through, and the
/// credential lockouts' in-process counts.
#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    /// The database, when `DATABASE_URL` is configured and reachable at startup.
    pub db: Option<Database>,
    /// The job queue requests dispatch to, when it connected at startup. Without
    /// one, outbox events wait for the scheduler's relay instead of dispatching
    /// their own; nothing is lost, delivery is just slower.
    pub queue: Option<Queue>,
    /// The broadcaster the WebSocket endpoints subscribe sockets with, from
    /// `BROADCAST_CONNECTION`: the log broadcaster (realtime off, the
    /// endpoints answer `503`) until `connect` builds the configured one.
    pub broadcaster: Broadcaster,
    /// Failed token attempts, counted in this process (see `http::guards`).
    pub lockout: Arc<CredentialLockout>,
    // cleanstack:web:start
    /// Failed login attempts, counted apart from token attempts as the reference
    /// keys its login limiter apart (see `http::guards`).
    pub login_lockout: Arc<CredentialLockout>,
    // cleanstack:web:end
}

impl AppState {
    pub fn new(config: Config, db: Option<Database>) -> Self {
        Self {
            config,
            db,
            queue: None,
            broadcaster: Broadcaster::log(),
            lockout: Arc::new(CredentialLockout::default()),
            // cleanstack:web:start
            login_lockout: Arc::new(CredentialLockout::default()),
            // cleanstack:web:end
        }
    }

    /// The same state dispatching to `queue`: how tests hand the edge a memory queue
    /// and assert on what a request dispatched.
    pub fn with_queue(mut self, queue: Queue) -> Self {
        self.queue = Some(queue);
        self
    }

    /// The same state broadcasting through `broadcaster`: how tests hand the
    /// edge a memory broadcaster and subscribe sockets without Redis.
    pub fn with_broadcaster(mut self, broadcaster: Broadcaster) -> Self {
        self.broadcaster = broadcaster;
        self
    }

    /// Connects to the database and the queue when they are configured, and
    /// builds the broadcaster the configuration asks for. A configured but
    /// unreachable database is reported, not fatal: health says so and the
    /// `/api` routes that need it answer `503`, which is what an operator needs
    /// while fixing the connection. An unreachable queue is the same shape: writes
    /// still record their outbox events, and the scheduler's relay delivers them
    /// until Redis is back. An unreachable broadcast Redis is the same again:
    /// the endpoints answer `503` until it is back, rather than the process
    /// refusing to serve at all.
    pub async fn connect(config: &Config) -> Self {
        let db = match &config.database_url {
            None => None,
            Some(url) => match Database::connect(url).await {
                Ok(db) => Some(db),
                Err(error) => {
                    tracing::warn!(%error, "DATABASE_URL is set but the database is unreachable");
                    None
                }
            },
        };
        let queue = match config.queue().await {
            Ok(queue) => Some(queue),
            Err(error) => {
                tracing::warn!(%error, "the queue is unreachable; outbox delivery waits for the scheduler");
                None
            }
        };
        let broadcaster = match config.broadcaster().await {
            Ok(broadcaster) => broadcaster,
            Err(error) => {
                tracing::warn!(%error, "the broadcast Redis is unreachable; realtime stays off");
                Broadcaster::log()
            }
        };
        Self {
            queue,
            broadcaster,
            ..Self::new(config.clone(), db)
        }
    }

    /// The database a route needs, or the `503` that says none is configured.
    pub fn require_db(&self) -> Result<&Database, HttpError> {
        self.db.as_ref().ok_or_else(HttpError::database_unavailable)
    }
}

/// The whole HTTP edge: `/api`, the documentation at `/docs` on a developer's
/// machine, correlation ids and CORS around all of it — and, in a full-stack
/// project, the web routes (the Inertia pages and the session routes), the
/// frontend build under `/build` and the favicon (see `http::assets`), sessions
/// in Redis (from `config.redis_url`) and the `Error` page for the web routes
/// that do not exist (JSON under `/api`). An API-only project serves none of the
/// web half (ADR 0006).
pub fn router(state: AppState) -> Router {
    let docs = state.config.is_local();
    // cleanstack:web:start
    let session_layer = http::sessions::session_layer(&state.config);
    // cleanstack:web:end
    let app = Router::new()
        .nest("/api", routes::api::routes(&state))
        // cleanstack:web:start
        .merge(routes::web::routes(&state))
        .route("/build/{*path}", get(http::assets::build_file))
        .route("/favicon.ico", get(http::assets::favicon))
        // cleanstack:web:end
        .with_state(state.clone());
    let app = if docs { app.merge(routes::docs::routes()) } else { app };

    // cleanstack:web:start
    let fallback_state = state.clone();
    // cleanstack:web:end
    app
        // cleanstack:web:start api=fallback
        .fallback(
            move |OriginalUri(uri): OriginalUri, session: Session, inertia: Inertia| {
                let state = fallback_state.clone();
                async move {
                    // An unknown `/api` route keeps the API's JSON; an unknown web
                    // route is the reference's `Error` page under the real `404`,
                    // for an Inertia visit and a first visit alike.
                    if uri.path() == "/api" || uri.path().starts_with("/api/") {
                        return HttpError::Message {
                            status: StatusCode::NOT_FOUND,
                            message: "Not Found".to_owned(),
                        }
                        .into_response();
                    }
                    let user = session_user(&state, &session).await.ok().flatten();
                    inertia
                        .render_error(&state, user.as_ref(), StatusCode::NOT_FOUND, "Not Found")
                        .await
                }
            },
        )
        // cleanstack:web:end
        .method_not_allowed_fallback(|| async {
            HttpError::Message {
                status: StatusCode::METHOD_NOT_ALLOWED,
                message: "Method Not Allowed".to_owned(),
            }
        })
        // cleanstack:web:start
        .layer(session_layer)
        // cleanstack:web:end
        .layer(from_fn_with_state(state, middleware::queue))
        .layer(from_fn(middleware::cors))
        .layer(from_fn(middleware::correlation_id))
}
