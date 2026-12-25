//! How failures become HTTP responses: the same statuses and JSON shapes the Laravel for
//! Rust reference renders, so API clients cannot tell the frameworks apart. A use case
//! error about one input field is a `422` with per-field errors; the rest carry a stable
//! `code` beside the human `message`.

use std::collections::BTreeMap;

use application::ApplicationError;
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::shared::RuleKind;
use serde_json::json;

/// An error ready to render as JSON.
#[derive(Debug)]
pub enum HttpError {
    /// `422`: one or more input fields to fix, keyed by field name.
    Validation(BTreeMap<String, Vec<String>>),
    /// A status with a stable, machine-readable code: `403`, `404`, `409`, `500`, `503`.
    Coded {
        status: StatusCode,
        code: &'static str,
        message: String,
    },
    /// A status with only a message, as the framework renders `401`, `404` and `429`.
    Message { status: StatusCode, message: String },
}

impl HttpError {
    /// A `422` about a single field.
    pub fn invalid(field: &str, message: impl Into<String>) -> Self {
        Self::Validation(BTreeMap::from([(field.to_owned(), vec![message.into()])]))
    }

    /// No (or an unknown) bearer token.
    pub fn unauthenticated() -> Self {
        Self::Message {
            status: StatusCode::UNAUTHORIZED,
            message: "Unauthenticated.".to_owned(),
        }
    }

    /// The route needs the database and none is configured (or reachable at startup):
    /// the application still answers health and version, and says plainly why the rest
    /// cannot run instead of failing as a `500`.
    pub fn database_unavailable() -> Self {
        Self::Coded {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "database_unavailable",
            message: "The database is not configured.".to_owned(),
        }
    }

    /// The WebSocket endpoints while realtime is off
    /// (`BROADCAST_CONNECTION=log`, the default): there is nothing to
    /// subscribe to, so the upgrade is refused rather than opened onto
    /// silence.
    pub fn broadcast_unavailable() -> Self {
        Self::Coded {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "broadcast_unavailable",
            message: "Realtime broadcasting is not enabled.".to_owned(),
        }
    }

    // cleanstack:web:start
    /// The session endpoints outside `local` and `testing` while no `APP_KEY` is
    /// configured: sessions stay off, explicitly, rather than sign their cookie
    /// with a weak or ephemeral key (see `Config::app_key`).
    pub fn app_key_unavailable() -> Self {
        Self::Coded {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "app_key_unavailable",
            message: "Sessions are not configured: set APP_KEY.".to_owned(),
        }
    }

    /// The web WebSocket upgrade (`/broadcasting/ws`) from an origin that is
    /// not this application's own — or with no `Origin` at all, which a
    /// browser never sends on a WebSocket handshake: the session cookie
    /// alone must not let another site open the socket (cross-site WebSocket
    /// hijacking), so the upgrade is refused before it happens. A
    /// non-browser client uses the bearer endpoint instead.
    pub fn origin_forbidden() -> Self {
        Self::Coded {
            status: StatusCode::FORBIDDEN,
            code: "origin_forbidden",
            message: "Cross-origin WebSocket connections are not allowed.".to_owned(),
        }
    }

    /// An unsafe web request whose CSRF header does not match the session's
    /// token: Laravel's `419`, answered by the verification middleware before
    /// the handler runs (see `http::csrf`).
    pub fn csrf_token_mismatch() -> Self {
        Self::Coded {
            status: StatusCode::from_u16(419).expect("419 is a valid status code"),
            code: "csrf_token_mismatch",
            message: "Page Expired.".to_owned(),
        }
    }

    // cleanstack:web:end

    /// An infrastructure failure: logged with its cause, answered without it.
    pub fn internal(source: impl std::fmt::Display) -> Self {
        tracing::error!(error = %source, "infrastructure failure");
        Self::Coded {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal_error",
            message: "Server Error".to_owned(),
        }
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        match self {
            Self::Validation(errors) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(json!({ "message": "The given data was invalid.", "errors": errors })),
            )
                .into_response(),
            Self::Coded { status, code, message } => {
                (status, Json(json!({ "message": message, "code": code }))).into_response()
            }
            Self::Message { status, message } => (status, Json(json!({ "message": message }))).into_response(),
        }
    }
}

/// Translates a use case's error into the response for it, mirroring the reference's
/// `src/http/errors.rs`: a rule about one field is a `422` for that field, `Forbidden`
/// rules are `403`, a missing aggregate is `404`, other broken rules conflict (`409`),
/// and an infrastructure failure is a `500` whose cause stays in the log.
pub trait OrHttp<T> {
    fn or_http(self) -> Result<T, HttpError>;
}

impl<T> OrHttp<T> for Result<T, ApplicationError> {
    fn or_http(self) -> Result<T, HttpError> {
        self.map_err(|error| match (&error, error.rule_kind()) {
            (ApplicationError::Infrastructure(_), _) => HttpError::internal(error),
            (_, Some(RuleKind::InvalidInput { field })) => HttpError::invalid(field, error.to_string()),
            (ApplicationError::Forbidden, _) | (_, Some(RuleKind::Forbidden)) => HttpError::Coded {
                status: StatusCode::FORBIDDEN,
                code: error.code(),
                message: error.to_string(),
            },
            (ApplicationError::NotFound, _) => HttpError::Coded {
                status: StatusCode::NOT_FOUND,
                code: error.code(),
                message: error.to_string(),
            },
            _ => HttpError::Coded {
                status: StatusCode::CONFLICT,
                code: error.code(),
                message: error.to_string(),
            },
        })
    }
}
