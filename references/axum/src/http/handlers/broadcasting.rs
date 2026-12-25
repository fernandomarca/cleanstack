//! The realtime WebSocket endpoints (ADR 0008 phase 4): `/api/broadcasting/ws`
//! in every project, authenticated by bearer token alone — a session cookie
//! does not authenticate it, as the reference's API guard is the bearer one —
//! and, in a full-stack project, `/broadcasting/ws`, authenticated by the
//! session cookie alone, a bearer token not opening it as it does not open
//! the web pages. The web upgrade also requires a same-origin `Origin`
//! header (see `web`): the cookie alone must not let another site open the
//! socket. There is no `/broadcasting/auth` signing endpoint: the
//! subscription is authorized on the already authenticated socket itself,
//! speaking the JSON frame protocol of `infrastructure::broadcast`. With
//! realtime off (`BROADCAST_CONNECTION=log`, the default) both upgrades
//! answer `503` (`broadcast_unavailable`) instead; a guest or the wrong
//! credential answers the edge's usual `401` JSON on either endpoint, never
//! a page redirect.

use std::collections::HashSet;

use application::Actor;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use infrastructure::broadcast::{ClientMessage, ServerMessage, Subscription, authorize};
// cleanstack:web:start
use tower_sessions::Session;
// cleanstack:web:end

use crate::AppState;
// cleanstack:web:start
use crate::http::actor::session_user;
// cleanstack:web:end
use crate::http::actor::{actor, bearer_user};
use crate::http::errors::HttpError;
use crate::http::openapi::{CodedErrorResponse, ErrorResponse};

/// Subscribe to realtime broadcasts over a WebSocket
///
/// Bearer token only: a session cookie does not authenticate this endpoint.
/// After the upgrade, send `{"type":"subscribe","channel":"private-users"}`
/// and the socket answers `subscribed` (or `subscription_error` with code
/// `forbidden`), then delivers each broadcast as an `event` frame;
/// `unsubscribe` stops a channel and `ping` is answered with `pong`. With
/// realtime off the upgrade answers `503` instead.
#[utoipa::path(
    get,
    path = "/api/broadcasting/ws",
    operation_id = "broadcasting.ws",
    tag = "broadcasting",
    security(("bearer" = [])),
    responses(
        (status = 101, description = "The WebSocket is upgraded; subscribe on the socket itself"),
        (status = 401, description = "No or unknown bearer token", body = ErrorResponse),
        (status = 503, description = "Realtime is off (BROADCAST_CONNECTION=log)", body = CodedErrorResponse),
    )
)]
pub async fn api(State(state): State<AppState>, headers: HeaderMap, request: Request) -> Response {
    if let Err(error) = realtime_on(&state) {
        return error.into_response();
    }
    let user = match bearer_user(&state, &headers).await {
        Ok(Some(user)) => user,
        Ok(None) => return HttpError::unauthenticated().into_response(),
        Err(error) => return error.into_response(),
    };
    let (mut parts, _body) = request.into_parts();
    upgrade_socket(&state, &mut parts, actor(&user)).await
}

// cleanstack:web:start
/// The web endpoint: the session cookie alone authenticates it, a bearer
/// token does not, and a guest answers `401` JSON rather than the login
/// redirect the pages give. Without an `APP_KEY` outside `local` and
/// `testing` no session could have been opened, so the answer is the
/// session endpoints' `503`, as on the pages.
///
/// A WebSocket handshake is not bound by the same-origin policy, so the
/// cookie alone would let any site the user visits open this socket with
/// their session (cross-site WebSocket hijacking). The upgrade therefore
/// also requires the `Origin` header browsers always send on the handshake
/// to name this application's own host; a cross-origin `Origin` — and a
/// missing one, which no browser sends — answers `403`
/// (`origin_forbidden`) after authentication, before the upgrade. A
/// non-browser client, which has no origin to name, uses the bearer
/// endpoint, where no cookie rides along and no `Origin` is required.
pub async fn web(State(state): State<AppState>, request: Request) -> Response {
    if let Err(error) = realtime_on(&state) {
        return error.into_response();
    }
    if !state.config.sessions_configured() {
        return HttpError::app_key_unavailable().into_response();
    }
    let (mut parts, _body) = request.into_parts();
    let session = match Session::from_request_parts(&mut parts, &state).await {
        Ok(session) => session,
        Err(_) => return HttpError::unauthenticated().into_response(),
    };
    let user = match session_user(&state, &session).await {
        Ok(Some(user)) => user,
        Ok(None) => return HttpError::unauthenticated().into_response(),
        Err(error) => return error.into_response(),
    };
    if !same_origin(&parts) {
        return HttpError::origin_forbidden().into_response();
    }
    upgrade_socket(&state, &mut parts, actor(&user)).await
}

/// Whether the handshake's `Origin` names this application's own host: the
/// origin's authority against the request's `Host` (or the URI authority
/// HTTP/2 carries instead), compared case-insensitively with the scheme's
/// default port implied on either side, so `https://example.com` matches a
/// `Host: example.com:443`. Anything else — a missing or unreadable
/// `Origin`, the opaque `null`, a scheme that is not `http`/`https`, a path
/// or userinfo an origin never carries, another host or port — is not
/// same-origin.
fn same_origin(parts: &Parts) -> bool {
    use axum::http::header::{HOST, ORIGIN};

    let Some(origin) = parts.headers.get(ORIGIN).and_then(|value| value.to_str().ok()) else {
        return false;
    };
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return false;
    }
    // A serialized origin is scheme and authority alone; tolerate the lone
    // trailing slash some clients add, nothing more.
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.contains(['/', '?', '#', '@']) {
        return false;
    }
    let host = parts
        .headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .or_else(|| parts.uri.authority().map(|authority| authority.as_str().to_owned()));
    let Some(host) = host else {
        return false;
    };
    match (
        normalized_authority(authority, &scheme),
        normalized_authority(&host, &scheme),
    ) {
        (Some(origin), Some(host)) => origin == host,
        _ => false,
    }
}

/// One authority as it compares: lowercased, the hostname's trailing dot
/// dropped, a port that is the scheme's default implied rather than named.
/// `None` for an authority no browser would name: empty, carrying characters
/// a host cannot, or a port that is not a number.
fn normalized_authority(authority: &str, scheme: &str) -> Option<String> {
    let authority = authority.trim().to_ascii_lowercase();
    if authority.is_empty()
        || !authority
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':' | '[' | ']'))
    {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        // An IPv6 literal: `[::1]` or `[::1]:8000`.
        let (host, rest) = rest.split_once(']')?;
        match rest {
            "" => (format!("[{host}]"), None),
            _ => (format!("[{host}]"), Some(rest.strip_prefix(':')?)),
        }
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => (host.to_owned(), Some(port)),
            Some(_) => return None,
            None => (authority.clone(), None),
        }
    };
    let host = host.strip_suffix('.').unwrap_or(&host);
    if host.is_empty() || host.starts_with('.') || host.contains("..") {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    match port {
        None => Some(host.to_owned()),
        Some(port) => {
            let port: u16 = port.parse().ok()?;
            if port == default_port {
                Some(host.to_owned())
            } else {
                Some(format!("{host}:{port}"))
            }
        }
    }
}

// cleanstack:web:end

/// Realtime must be on before either endpoint authenticates anyone: with
/// the log broadcaster there is nothing to subscribe to, whoever asks.
fn realtime_on(state: &AppState) -> Result<(), HttpError> {
    if state.broadcaster.enabled() {
        Ok(())
    } else {
        Err(HttpError::broadcast_unavailable())
    }
}

/// Upgrades the authenticated request, its ear on the broadcaster opened
/// first so no broadcast published after the `subscribed` acknowledgement
/// can slip past a subscription that was not listening yet. A request that
/// is not a WebSocket upgrade at all answers `400`, after the `503` and
/// `401` above have had their say.
async fn upgrade_socket(state: &AppState, parts: &mut Parts, actor: Actor) -> Response {
    let Ok(upgrade) = WebSocketUpgrade::from_request_parts(parts, state).await else {
        return HttpError::Message {
            status: StatusCode::BAD_REQUEST,
            message: "A WebSocket upgrade is required.".to_owned(),
        }
        .into_response();
    };
    let subscription = match state.broadcaster.subscribe().await {
        Ok(Some(subscription)) => subscription,
        Ok(None) => return HttpError::broadcast_unavailable().into_response(),
        Err(error) => return HttpError::internal(error).into_response(),
    };
    upgrade.on_upgrade(move |socket| serve(socket, subscription, actor))
}

/// One authenticated socket: client frames subscribe, unsubscribe and ping,
/// broadcasts arrive for the channels this socket subscribed to, in the
/// sequence they were published. Subscribing twice is idempotent —
/// acknowledged again, delivered once — and a denied or malformed message
/// never closes the socket.
async fn serve(socket: WebSocket, mut subscription: Subscription, actor: Actor) {
    let mut socket = socket;
    let mut channels: HashSet<String> = HashSet::new();
    loop {
        tokio::select! {
            message = socket.recv() => {
                let reply = match message {
                    Some(Ok(Message::Text(frame))) => answer(&frame, &actor, &mut channels),
                    Some(Ok(Message::Binary(_))) => Some(ServerMessage::invalid_message()),
                    // Protocol ping/pong needs no answer of ours: the
                    // transport replies to a ping itself, and the frame
                    // protocol's ping is the text message above.
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => None,
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Err(_)) => break,
                };
                if let Some(reply) = reply
                    && socket.send(Message::Text(reply.to_frame().into())).await.is_err()
                {
                    break;
                }
            }
            event = subscription.recv() => {
                let Some(event) = event else { break };
                if channels.contains(&event.channel)
                    && socket
                        .send(Message::Text(ServerMessage::event(event).to_frame().into()))
                        .await
                        .is_err()
                {
                    break;
                }
            }
        }
    }
}

/// What one client frame is answered with, updating the socket's
/// subscriptions: a channel is added only when this user may follow it,
/// removed on unsubscribe whether it was followed or not, and anything
/// that is not a known message is `invalid_message`, the socket staying
/// open.
fn answer(frame: &str, actor: &Actor, channels: &mut HashSet<String>) -> Option<ServerMessage> {
    match ClientMessage::parse(frame) {
        Some(ClientMessage::Subscribe { channel }) => {
            if authorize(&channel, actor.id, actor.is_admin) {
                channels.insert(channel.clone());
                Some(ServerMessage::subscribed(channel))
            } else {
                Some(ServerMessage::subscription_error(channel))
            }
        }
        Some(ClientMessage::Unsubscribe { channel }) => {
            channels.remove(&channel);
            Some(ServerMessage::unsubscribed(channel))
        }
        Some(ClientMessage::Ping) => Some(ServerMessage::Pong),
        None => Some(ServerMessage::invalid_message()),
    }
}

// cleanstack:web:start
#[cfg(test)]
mod same_origin_tests {
    use axum::http::Request;

    use super::same_origin;

    fn handshake(origin: Option<&str>, host: &str) -> bool {
        let mut builder = Request::builder().uri("/broadcasting/ws").header("host", host);
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        let (parts, _body) = builder.body(()).unwrap().into_parts();
        same_origin(&parts)
    }

    #[test]
    fn the_applications_own_origin_is_same_origin() {
        assert!(handshake(Some("http://example.com"), "example.com"));
        assert!(handshake(Some("https://example.com"), "example.com:443"));
        assert!(handshake(Some("http://example.com:80"), "example.com"));
        assert!(handshake(Some("http://EXAMPLE.com:8000"), "example.com:8000"));
        assert!(handshake(Some("http://127.0.0.1:8000"), "127.0.0.1:8000"));
    }

    #[test]
    fn another_origin_or_none_is_refused() {
        assert!(!handshake(Some("https://evil.example.com"), "example.com"));
        assert!(!handshake(Some("http://example.com:8000"), "example.com"));
        assert!(!handshake(Some("http://example.com.evil.com"), "example.com"));
        assert!(!handshake(Some("null"), "example.com"));
        assert!(!handshake(Some("http://example.com@evil.com"), "example.com"));
        assert!(!handshake(None, "example.com"));
    }
}
// cleanstack:web:end
