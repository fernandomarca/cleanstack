//! Realtime broadcasting at the HTTP edge (ADR 0008 phase 4, first slice): the
//! WebSocket endpoints, their authentication (session on the web endpoint,
//! bearer on the API one), private-channel authorization, the JSON frame
//! protocol, and event delivery from the outbox relay over Redis pub/sub.
//! Black-box by contract: the application is configured only through the
//! environment (`BROADCAST_CONNECTION`, `REDIS_URL`, …), served on a real
//! socket the way `main` serves it, and driven with a real WebSocket client;
//! writes go through the `/api` and delivery through the `outbox:relay`
//! console command, as another process would run it. Gated on
//! `TEST_DATABASE_URL` and `TEST_REDIS_URL` (see `tests/support`).

mod support;

use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;

use app::config::Config;
use app::console::{self, Command};
use app::{AppState, router};
use axum::http::StatusCode;
// cleanstack:web:start
use axum::http::Method;
// cleanstack:web:end
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use support::{TestApp, TestDb, seed_user};
// cleanstack:web:start
use support::{PASSWORD, cookie_pair, csrf_handshake, set_cookie_headers};
// cleanstack:web:end
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

/// The signing key every instance in a test shares, so a session opened
/// through one instance authenticates on another, as in production.
const APP_KEY: &str = "broadcasting-test-app-key-0123456789abcdef0123456789abcdef0123";

/// How long a frame may take to arrive before the test gives up on it.
const FRAME_TIMEOUT: Duration = Duration::from_secs(5);
/// How long to listen for a frame that must not arrive.
const SILENCE: Duration = Duration::from_millis(800);

macro_rules! realtime_or_skip {
    () => {{
        let redis = crate::test_redis_or_skip!();
        let test = crate::test_db_or_skip!();
        (test, redis)
    }};
}

/// Serializes the environment swaps below: configuration is read from the
/// process environment, so two tests building configs at once must not see
/// each other's values. Held only for the synchronous read.
static ENV_LOCK: Mutex<()> = Mutex::new(());

/// The configuration an operator would get from this environment: the scratch
/// database, the test Redis, `BROADCAST_CONNECTION` as given (`None` leaves
/// it unset, the `log` default).
fn config(test: &TestDb, redis_url: &str, broadcast: Option<&str>) -> Config {
    config_from_env(&[
        ("APP_ENV", Some("testing")),
        ("APP_KEY", Some(APP_KEY)),
        ("DATABASE_URL", Some(test.url.as_str())),
        ("REDIS_URL", Some(redis_url)),
        ("QUEUE_CONNECTION", Some("memory")),
        ("BROADCAST_CONNECTION", broadcast),
    ])
    .expect("the test environment is a valid configuration")
}

fn config_from_env(vars: &[(&str, Option<&str>)]) -> Result<Config, String> {
    let _guard = ENV_LOCK.lock().unwrap();
    let previous: Vec<(&str, Option<String>)> = vars.iter().map(|(key, _)| (*key, std::env::var(key).ok())).collect();
    // SAFETY: every swap happens under ENV_LOCK and is undone before the
    // guard drops, so no other test in this binary reads a half-set
    // environment through this helper.
    unsafe {
        for (key, value) in vars {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
    let config = Config::from_env();
    unsafe {
        for (key, value) in previous {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
    config
}

/// One serving instance of the application, on an ephemeral port, started the
/// way `main` starts it: environment configuration, connected state, the
/// router with peer addresses.
struct Server {
    addr: SocketAddr,
    task: tokio::task::JoinHandle<()>,
}

impl Server {
    async fn start(config: Config) -> Self {
        let state = AppState::connect(&config).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(
                listener,
                router(state).into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        });
        Self { addr, task }
    }

    /// The realtime server of a test: broadcasting on, over Redis.
    async fn realtime(test: &TestDb, redis_url: &str) -> Self {
        Self::start(config(test, redis_url, Some("redis"))).await
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Opens a WebSocket to `path` with the given headers. A refused upgrade
/// comes back as its HTTP status and body, the way a client sees it.
async fn connect(server: &Server, path: &str, headers: &[(&str, &str)]) -> Result<Ws, (StatusCode, String)> {
    let mut request = format!("ws://{}{path}", server.addr).into_client_request().unwrap();
    for (name, value) in headers {
        request.headers_mut().insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            value.parse().unwrap(),
        );
    }
    match connect_async(request).await {
        Ok((ws, _response)) => Ok(ws),
        Err(WsError::Http(response)) => Err((
            StatusCode::from_u16(response.status().as_u16()).unwrap(),
            String::from_utf8_lossy(response.body().as_deref().unwrap_or_default()).into_owned(),
        )),
        Err(error) => panic!("the upgrade to {path} failed before HTTP answered: {error}"),
    }
}

async fn connect_bearer(server: &Server, path: &str, token: &str) -> Ws {
    connect(server, path, &[("authorization", &format!("Bearer {token}"))])
        .await
        .unwrap_or_else(|(status, body)| panic!("the bearer upgrade to {path} succeeds, got {status}: {body}"))
}

/// The refusal a guest (or the wrong credential) gets: `401` with the edge's
/// usual JSON, on the web endpoint too — never a page redirect.
fn assert_unauthenticated(refusal: (StatusCode, String)) {
    let (status, body) = refusal;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "body: {body}");
    let json: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("401 answers JSON: {body}"));
    assert_eq!(json["message"], "Unauthenticated.", "body: {body}");
}

async fn send(ws: &mut Ws, frame: Value) {
    ws.send(Message::Text(frame.to_string().into())).await.unwrap();
}

async fn send_raw(ws: &mut Ws, text: &str) {
    ws.send(Message::Text(text.to_owned().into())).await.unwrap();
}

/// The next JSON text frame, skipping protocol pings; a close or a timeout
/// fails the test saying what was being waited for.
async fn recv(ws: &mut Ws, waiting_for: &str) -> Value {
    let deadline = tokio::time::Instant::now() + FRAME_TIMEOUT;
    loop {
        let message = tokio::time::timeout_at(deadline, ws.next())
            .await
            .unwrap_or_else(|_| panic!("no frame within {FRAME_TIMEOUT:?} waiting for {waiting_for}"))
            .unwrap_or_else(|| panic!("the socket closed waiting for {waiting_for}"))
            .unwrap_or_else(|error| panic!("the socket failed waiting for {waiting_for}: {error}"));
        match message {
            Message::Text(text) => {
                return serde_json::from_str(&text).unwrap_or_else(|_| panic!("a text frame is JSON, got: {text}"));
            }
            Message::Ping(_) | Message::Pong(_) => {}
            other => panic!("unexpected frame waiting for {waiting_for}: {other:?}"),
        }
    }
}

/// Asserts no frame arrives for a short while: the event that must not be
/// delivered (again, or to this subscriber) really is not.
async fn assert_silence(ws: &mut Ws, because: &str) {
    match tokio::time::timeout(SILENCE, ws.next()).await {
        Err(_elapsed) => {}
        Ok(Some(Ok(Message::Ping(_)))) | Ok(Some(Ok(Message::Pong(_)))) => {}
        Ok(other) => panic!("a frame arrived although {because}: {other:?}"),
    }
}

async fn subscribe(ws: &mut Ws, channel: &str) {
    send(ws, json!({ "type": "subscribe", "channel": channel })).await;
    let frame = recv(ws, "the subscribed acknowledgement").await;
    assert_eq!(
        frame,
        json!({ "type": "subscribed", "channel": channel }),
        "subscribing to {channel} is acknowledged"
    );
}

async fn subscribe_denied(ws: &mut Ws, channel: &str) {
    send(ws, json!({ "type": "subscribe", "channel": channel })).await;
    let frame = recv(ws, "the subscription error").await;
    assert_eq!(
        frame,
        json!({ "type": "subscription_error", "channel": channel, "code": "forbidden" }),
        "subscribing to {channel} is denied without saying whether it exists"
    );
}

// cleanstack:web:start
/// Logs in through the web routes (an instance sharing the database, the
/// Redis session store and the signing key) and returns the cookie header a
/// browser would send back.
async fn log_in(test: &TestDb, redis_url: &str, email: &str) -> String {
    let app: TestApp = test.session_app_in_env_with_key(redis_url, "testing", APP_KEY);
    let (cookie, token) = csrf_handshake(&app).await;
    let response = app
        .request(
            Method::POST,
            "/login",
            None,
            Some(json!({ "email": email, "password": PASSWORD })),
            &[("cookie", &cookie), ("x-xsrf-token", &token)],
        )
        .await;
    assert!(
        response.status.is_success(),
        "login succeeds ({}): {}",
        response.status,
        response.text
    );
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
        .unwrap_or_else(|| panic!("login sets the session cookie: {:?}", response.headers));
    let xsrf = cookie_pair(&response, "XSRF-TOKEN").expect("login sets the XSRF-TOKEN cookie");
    format!("{session}; {xsrf}")
}
// cleanstack:web:end

/// Delivers the pending outbox the way another process would: the
/// `outbox:relay` console command under its own environment configuration,
/// broadcasting over Redis. Publication must reach subscribers connected to
/// the serving instance through pub/sub, not through shared memory.
async fn relay(test: &TestDb, redis_url: &str) {
    let outcome = console::execute(
        &config(test, redis_url, Some("redis")),
        Command::OutboxRelay { limit: 500 },
    )
    .await;
    assert_eq!(
        outcome.code, 0,
        "outbox:relay succeeds: {} {}",
        outcome.stdout, outcome.stderr
    );
}

/// Registers a user through the API as `admin` and returns the new id.
async fn register_user(app: &TestApp, admin_token: &str, email: &str) -> String {
    let response = app
        .post(
            "/api/users",
            Some(admin_token),
            json!({
                "name": "Broadcast Subject",
                "email": email,
                "password": "a-secure-password-123",
                "password_confirmation": "a-secure-password-123",
            }),
        )
        .await;
    response.assert_created();
    response.json()["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_guest_is_refused_on_both_websocket_endpoints() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;

    // cleanstack:web:start
    assert_unauthenticated(connect(&server, "/broadcasting/ws", &[]).await.unwrap_err());
    // cleanstack:web:end
    assert_unauthenticated(connect(&server, "/api/broadcasting/ws", &[]).await.unwrap_err());
    // An unknown bearer is a guest, not a subscription.
    assert_unauthenticated(
        connect(
            &server,
            "/api/broadcasting/ws",
            &[("authorization", "Bearer not-a-real-token")],
        )
        .await
        .unwrap_err(),
    );

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn a_bearer_token_subscribes_to_the_users_channel_on_the_api_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;

    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &member.token).await;
    subscribe(&mut ws, "private-users").await;

    drop(server);
    test.cleanup().await;
}

// cleanstack:web:start
#[tokio::test]
async fn a_session_subscribes_to_the_users_channel_on_the_web_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&test, &redis, "member@example.test").await;

    // As a browser sends it: the session cookie and a same-origin `Origin`.
    let origin = format!("http://{}", server.addr);
    let mut ws = connect(&server, "/broadcasting/ws", &[("cookie", &cookie), ("origin", &origin)])
        .await
        .unwrap_or_else(|(status, body)| panic!("the session upgrade succeeds, got {status}: {body}"));
    subscribe(&mut ws, "private-users").await;

    drop(server);
    test.cleanup().await;
}
// cleanstack:web:end

// cleanstack:web:start
#[tokio::test]
async fn a_cross_origin_session_upgrade_is_refused_on_the_web_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&test, &redis, "member@example.test").await;

    // Another site riding the session cookie (cross-site WebSocket
    // hijacking) is refused before the upgrade, however valid the session.
    let (status, body) = connect(
        &server,
        "/broadcasting/ws",
        &[("cookie", &cookie), ("origin", "https://evil.example.test")],
    )
    .await
    .unwrap_err();
    assert_eq!(status, StatusCode::FORBIDDEN, "body: {body}");
    let json: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("403 answers JSON: {body}"));
    assert_eq!(json["code"], "origin_forbidden", "body: {body}");

    // No `Origin` at all is refused the same way: a browser always sends
    // one on the handshake, and a non-browser client uses the bearer
    // endpoint instead.
    let (status, body) = connect(&server, "/broadcasting/ws", &[("cookie", &cookie)])
        .await
        .unwrap_err();
    assert_eq!(status, StatusCode::FORBIDDEN, "body: {body}");
    let json: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("403 answers JSON: {body}"));
    assert_eq!(json["code"], "origin_forbidden", "body: {body}");

    // The application's own origin still subscribes.
    let origin = format!("http://{}", server.addr);
    let mut ws = connect(&server, "/broadcasting/ws", &[("cookie", &cookie), ("origin", &origin)])
        .await
        .unwrap_or_else(|(status, body)| panic!("the same-origin upgrade succeeds, got {status}: {body}"));
    subscribe(&mut ws, "private-users").await;

    drop(server);
    test.cleanup().await;
}
// cleanstack:web:end

// cleanstack:web:start
#[tokio::test]
async fn a_bearer_token_does_not_authenticate_the_web_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;

    assert_unauthenticated(
        connect(
            &server,
            "/broadcasting/ws",
            &[("authorization", &format!("Bearer {}", member.token))],
        )
        .await
        .unwrap_err(),
    );

    drop(server);
    test.cleanup().await;
}
// cleanstack:web:end

// cleanstack:web:start
#[tokio::test]
async fn a_session_cookie_does_not_authenticate_the_api_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&test, &redis, "member@example.test").await;

    assert_unauthenticated(
        connect(&server, "/api/broadcasting/ws", &[("cookie", &cookie)])
            .await
            .unwrap_err(),
    );

    drop(server);
    test.cleanup().await;
}
// cleanstack:web:end

// cleanstack:skip:start
#[tokio::test]
async fn only_the_customer_and_admins_subscribe_to_an_orders_channel() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let owner = seed_user(&test.db, "Owner", "owner@example.test", "member").await;
    let other = seed_user(&test.db, "Other", "other@example.test", "member").await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let channel = format!("private-orders.{}", owner.id);

    let mut owner_ws = connect_bearer(&server, "/api/broadcasting/ws", &owner.token).await;
    subscribe(&mut owner_ws, &channel).await;

    let mut admin_ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut admin_ws, &channel).await;

    let mut other_ws = connect_bearer(&server, "/api/broadcasting/ws", &other.token).await;
    subscribe_denied(&mut other_ws, &channel).await;

    drop(server);
    test.cleanup().await;
}
// cleanstack:skip:end

#[tokio::test]
async fn unknown_and_malformed_channels_are_denied_the_same_way() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &member.token).await;

    for channel in [
        "private-nope",
        "users",
        // cleanstack:skip:start
        "private-orders",
        "private-orders.not-a-uuid",
        // cleanstack:skip:end
        "",
    ] {
        subscribe_denied(&mut ws, channel).await;
    }

    // Denials do not close the socket: a known channel still subscribes.
    subscribe(&mut ws, "private-users").await;

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn with_broadcasting_off_the_upgrade_answers_503() {
    let (test, redis) = realtime_or_skip!();
    // Unset is the `log` default: realtime off, current behaviour preserved.
    let server = Server::start(config(&test, &redis, None)).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    // cleanstack:web:start
    let cookie = log_in(&test, &redis, "member@example.test").await;
    // cleanstack:web:end

    // cleanstack:web:start
    let web_attempt = Some(("/broadcasting/ws", vec![("cookie", cookie)]));
    // cleanstack:web:end
    let attempts = [
        Some((
            "/api/broadcasting/ws",
            vec![("authorization", format!("Bearer {}", member.token))],
        )),
        // cleanstack:web:start
        web_attempt,
        // cleanstack:web:end
    ]
    .into_iter()
    .flatten();
    for (path, headers) in attempts {
        let headers: Vec<(&str, &str)> = headers.iter().map(|(name, value)| (*name, value.as_str())).collect();
        let (status, body) = connect(&server, path, &headers).await.unwrap_err();
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path} body: {body}");
        let json: Value = serde_json::from_str(&body).unwrap_or_else(|_| panic!("503 answers JSON: {body}"));
        assert_eq!(json["code"], "broadcast_unavailable", "{path} body: {body}");
    }

    drop(server);
    test.cleanup().await;
}

#[test]
fn an_unknown_broadcast_connection_is_refused_by_name() {
    let error = config_from_env(&[("BROADCAST_CONNECTION", Some("pusher"))]).unwrap_err();
    assert!(error.contains("BROADCAST_CONNECTION"), "{error}");
}

#[tokio::test]
async fn there_is_no_broadcasting_auth_endpoint() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let app = test.app();

    // Authorization happens on the authenticated socket itself; the
    // reference's signing endpoint does not exist here in either mode.
    app.post(
        "/api/broadcasting/auth",
        Some(&member.token),
        json!({ "channel_name": "private-users", "socket_id": "1.1" }),
    )
    .await
    .assert_not_found();
    let (status, _body) = connect(&server, "/broadcasting/auth", &[]).await.unwrap_err();
    assert_eq!(status, StatusCode::NOT_FOUND);

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn a_created_user_is_broadcast_with_its_exact_payload() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    let created = register_user(&test.app(), &admin.token, "created@example.test").await;
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the UserCreated event").await;
    assert_eq!(
        frame,
        json!({
            "type": "event",
            "channel": "private-users",
            "event": "UserCreated",
            "data": { "user_id": created, "created_by": admin.id.to_string() },
        }),
        "the payload carries ids only: no email, no name"
    );

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn an_updated_user_is_broadcast_with_its_exact_payload() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.test", "member").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    test.app()
        .put(
            &format!("/api/users/{}", jane.id),
            Some(&admin.token),
            json!({
                "name": "Jane Smith",
                "email": "jane.smith@example.test",
                "role": "member",
                "expected_version": 1,
            }),
        )
        .await
        .assert_ok();
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the UserUpdated event").await;
    assert_eq!(
        frame,
        json!({
            "type": "event",
            "channel": "private-users",
            "event": "UserUpdated",
            "data": { "user_id": jane.id.to_string(), "updated_by": admin.id.to_string() },
        }),
        "the payload carries ids only: no email, no name"
    );

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn a_removed_user_is_broadcast_with_its_exact_payload() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.test", "member").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    test.app()
        .delete(&format!("/api/users/{}", jane.id), Some(&admin.token))
        .await
        .assert_no_content();
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the UserRemoved event").await;
    assert_eq!(
        frame,
        json!({
            "type": "event",
            "channel": "private-users",
            "event": "UserRemoved",
            "data": { "user_id": jane.id.to_string(), "removed_by": admin.id.to_string() },
        }),
        "the payload carries ids only: no email, no name"
    );

    drop(server);
    test.cleanup().await;
}

// cleanstack:skip:start
/// The prices the order tests order at: both SKUs cost 12.50 in BRL.
async fn price_list(test: &TestDb) {
    for sku in ["AB-1", "CD-2"] {
        test.db
            .execute_unprepared(&format!(
                "INSERT INTO prices (id, sku, currency, unit_price_minor, created_at, updated_at) \
                 VALUES ('{}', '{sku}', 'BRL', 1250, now(), now())",
                uuid::Uuid::now_v7()
            ))
            .await
            .unwrap();
    }
}
// cleanstack:skip:end

// cleanstack:skip:start
#[tokio::test]
async fn placed_and_cancelled_orders_are_broadcast_to_their_customer() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    price_list(&test).await;
    let jane = seed_user(&test.db, "Jane", "jane@example.test", "member").await;
    let channel = format!("private-orders.{}", jane.id);
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &jane.token).await;
    subscribe(&mut ws, &channel).await;

    let app = test.app();
    let created = app
        .post("/api/orders", Some(&jane.token), json!({ "currency": "brl" }))
        .await;
    created.assert_created();
    let order = created.json()["id"].as_str().unwrap().to_owned();
    app.post(
        &format!("/api/orders/{order}/lines"),
        Some(&jane.token),
        json!({ "sku": "AB-1", "quantity": 2, "expected_version": 1 }),
    )
    .await
    .assert_ok();
    app.post(
        &format!("/api/orders/{order}/placement"),
        Some(&jane.token),
        json!({ "expected_version": 2 }),
    )
    .await
    .assert_ok();
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the OrderPlaced event").await;
    assert_eq!(
        frame,
        json!({
            "type": "event",
            "channel": channel,
            "event": "OrderPlaced",
            "data": {
                "order_id": order,
                "customer_id": jane.id.to_string(),
                "total_minor": 2500,
                "currency": "BRL",
            },
        })
    );

    app.post(
        &format!("/api/orders/{order}/cancellation"),
        Some(&jane.token),
        json!({}),
    )
    .await
    .assert_ok();
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the OrderCancelled event").await;
    assert_eq!(
        frame,
        json!({
            "type": "event",
            "channel": channel,
            "event": "OrderCancelled",
            "data": { "order_id": order, "customer_id": jane.id.to_string() },
        })
    );

    drop(server);
    test.cleanup().await;
}
// cleanstack:skip:end

#[tokio::test]
async fn events_published_in_sequence_arrive_in_the_same_order() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    let app = test.app();
    let first = register_user(&app, &admin.token, "first@example.test").await;
    let second = register_user(&app, &admin.token, "second@example.test").await;
    // One relay delivers both, in the sequence they were recorded.
    relay(&test, &redis).await;

    for expected in [first, second] {
        let frame = recv(&mut ws, "the next UserCreated event").await;
        assert_eq!(frame["event"], "UserCreated", "frame: {frame}");
        assert_eq!(frame["data"]["user_id"], expected, "frame: {frame}");
    }

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn unsubscribing_stops_delivery_for_that_channel() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    send(&mut ws, json!({ "type": "unsubscribe", "channel": "private-users" })).await;
    let frame = recv(&mut ws, "the unsubscribed acknowledgement").await;
    assert_eq!(frame, json!({ "type": "unsubscribed", "channel": "private-users" }));

    register_user(&test.app(), &admin.token, "unseen@example.test").await;
    relay(&test, &redis).await;
    assert_silence(&mut ws, "the channel was unsubscribed before the event").await;

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn subscribing_twice_delivers_each_event_once() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;
    // Idempotent: acknowledged again, not registered again.
    subscribe(&mut ws, "private-users").await;

    let created = register_user(&test.app(), &admin.token, "once@example.test").await;
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the UserCreated event").await;
    assert_eq!(frame["data"]["user_id"], created, "frame: {frame}");
    assert_silence(&mut ws, "a duplicate subscription delivers only once").await;

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn ping_is_answered_with_pong() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &member.token).await;

    send(&mut ws, json!({ "type": "ping" })).await;
    assert_eq!(recv(&mut ws, "the pong").await, json!({ "type": "pong" }));

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn an_invalid_message_answers_an_error_and_the_socket_stays_open() {
    let (test, redis) = realtime_or_skip!();
    let server = Server::realtime(&test, &redis).await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let mut ws = connect_bearer(&server, "/api/broadcasting/ws", &member.token).await;

    for invalid in [
        "not json at all",
        r#"{"type":"teleport"}"#,
        r#"{"channel":"private-users"}"#,
    ] {
        send_raw(&mut ws, invalid).await;
        let frame = recv(&mut ws, "the invalid_message error").await;
        assert_eq!(
            frame,
            json!({ "type": "error", "code": "invalid_message" }),
            "after sending {invalid}"
        );
    }

    // Still usable afterwards.
    subscribe(&mut ws, "private-users").await;

    drop(server);
    test.cleanup().await;
}

#[tokio::test]
async fn an_event_relayed_by_another_process_reaches_the_subscriber() {
    let (test, redis) = realtime_or_skip!();
    // Two serving instances sharing the database and Redis, as two web
    // processes would; the subscriber hangs off the first.
    let first = Server::realtime(&test, &redis).await;
    let second = Server::realtime(&test, &redis).await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let mut ws = connect_bearer(&first, "/api/broadcasting/ws", &admin.token).await;
    subscribe(&mut ws, "private-users").await;

    // The write and the relay happen away from the subscriber's instance:
    // only Redis pub/sub can carry the event to it.
    let created = register_user(&test.app(), &admin.token, "elsewhere@example.test").await;
    relay(&test, &redis).await;

    let frame = recv(&mut ws, "the UserCreated event from the other process").await;
    assert_eq!(frame["event"], "UserCreated", "frame: {frame}");
    assert_eq!(frame["channel"], "private-users", "frame: {frame}");
    assert_eq!(frame["data"]["user_id"], created, "frame: {frame}");
    assert_eq!(frame["data"]["created_by"], admin.id.to_string(), "frame: {frame}");

    drop(second);
    drop(first);
    test.cleanup().await;
}
