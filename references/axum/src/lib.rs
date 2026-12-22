//! The Axum edge (ADR 0008): configuration, the database connection, and the HTTP API
//! over the core — `core/domain` and `core/application`, identical to the Laravel for
//! Rust reference's, with their SeaORM adapters in `core/infrastructure`. Handlers are
//! thin: an `Authenticated` extractor resolves the bearer token or the session
//! cookie to an `Actor`,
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
use axum::extract::OriginalUri;
use axum::http::StatusCode;
use axum::middleware::{from_fn, from_fn_with_state};
use axum::response::IntoResponse;
use axum::routing::get;
use infrastructure::queue::Queue;
use infrastructure::shared::Database;
use tower_sessions::Session;

use crate::config::Config;
use crate::http::actor::session_user;
use crate::http::errors::HttpError;
use crate::http::guards::CredentialLockout;
use crate::http::inertia::Inertia;
use crate::http::middleware;

/// What every handler may reach: the configuration, the database and the queue
/// when they are configured, and the credential lockouts' in-process counts.
#[derive(Clone)]
pub struct AppState {
    pub config: Config,
    /// The database, when `DATABASE_URL` is configured and reachable at startup.
    pub db: Option<Database>,
    /// The job queue requests dispatch to, when it connected at startup. Without
    /// one, outbox events wait for the scheduler's relay instead of dispatching
    /// their own; nothing is lost, delivery is just slower.
    pub queue: Option<Queue>,
    /// Failed token attempts, counted in this process (see `http::guards`).
    pub lockout: Arc<CredentialLockout>,
    /// Failed login attempts, counted apart from token attempts as the reference
    /// keys its login limiter apart (see `http::guards`).
    pub login_lockout: Arc<CredentialLockout>,
}

impl AppState {
    pub fn new(config: Config, db: Option<Database>) -> Self {
        Self {
            config,
            db,
            queue: None,
            lockout: Arc::new(CredentialLockout::default()),
            login_lockout: Arc::new(CredentialLockout::default()),
        }
    }

    /// The same state dispatching to `queue`: how tests hand the edge a memory queue
    /// and assert on what a request dispatched.
    pub fn with_queue(mut self, queue: Queue) -> Self {
        self.queue = Some(queue);
        self
    }

    /// Connects to the database and the queue when they are configured. A configured
    /// but unreachable database is reported, not fatal: health says so and the
    /// `/api` routes that need it answer `503`, which is what an operator needs
    /// while fixing the connection. An unreachable queue is the same shape: writes
    /// still record their outbox events, and the scheduler's relay delivers them
    /// until Redis is back.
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
        Self {
            queue,
            ..Self::new(config.clone(), db)
        }
    }

    /// The database a route needs, or the `503` that says none is configured.
    pub fn require_db(&self) -> Result<&Database, HttpError> {
        self.db.as_ref().ok_or_else(HttpError::database_unavailable)
    }
}

/// The whole HTTP edge: `/api`, the web routes (the Inertia pages and the
/// session routes), the frontend build under `/build` and the favicon (see
/// `http::assets`), the documentation at `/docs` on a developer's machine,
/// sessions in Redis (from
/// `config.redis_url`), correlation ids and CORS around all of it, and the
/// `Error` page for the web routes that do not exist (JSON under `/api`).
pub fn router(state: AppState) -> Router {
    let docs = state.config.is_local();
    let session_layer = http::sessions::session_layer(&state.config);
    let app = Router::new()
        .nest("/api", routes::api::routes(&state))
        .merge(routes::web::routes(&state))
        .route("/build/{*path}", get(http::assets::build_file))
        .route("/favicon.ico", get(http::assets::favicon))
        .with_state(state.clone());
    let app = if docs { app.merge(routes::docs::routes()) } else { app };

    let fallback_state = state.clone();
    app.fallback(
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
    .method_not_allowed_fallback(|| async {
        HttpError::Message {
            status: StatusCode::METHOD_NOT_ALLOWED,
            message: "Method Not Allowed".to_owned(),
        }
    })
    .layer(session_layer)
    .layer(from_fn_with_state(state, middleware::queue))
    .layer(from_fn(middleware::cors))
    .layer(from_fn(middleware::correlation_id))
}
