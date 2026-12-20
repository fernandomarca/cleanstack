//! CSRF protection on the web/session routes (ADR 0008 phase 3, second slice),
//! mirroring Laravel: a per-session token, issued to the guest session by the
//! safe `GET /login` in the JS-readable `XSRF-TOKEN` cookie, echoed back in
//! the `X-XSRF-TOKEN` or `X-CSRF-TOKEN` header on unsafe methods, rotated on
//! login, invalidated on logout, and answered with `419` on a mismatch —
//! without running the handler. Safe methods are exempt, and on the `/api`
//! the same token guards the mutations the session cookie authenticates,
//! Sanctum-style, while bearer requests stay exempt (the full contract is in
//! `tests/inertia.rs`). Gated on `TEST_DATABASE_URL` and
//! `TEST_REDIS_URL` (see `tests/support`).

mod support;

use axum::http::{Method, StatusCode};
use serde_json::json;
use support::{
    PASSWORD, TestApp, TestResponse, cookie_pair, cookie_value, csrf_handshake, seed_user, set_cookie_header,
    set_cookie_headers,
};

/// Both gates, Redis first so a missing Redis skips before a scratch database
/// exists to leak.
macro_rules! session_or_skip {
    () => {{
        let redis = crate::test_redis_or_skip!();
        let test = crate::test_db_or_skip!();
        (test, redis)
    }};
}

/// The `419` Laravel answers a CSRF mismatch with, body and all.
fn assert_page_expired(response: &TestResponse) {
    response.assert_status(StatusCode::from_u16(419).expect("419 is a status"));
    assert_eq!(
        response.json(),
        json!({ "message": "Page Expired.", "code": "csrf_token_mismatch" }),
        "the mismatch body is exact"
    );
}

/// The `name=value` session pair inside a combined `Cookie` header: the pair
/// that is not the `XSRF-TOKEN` one.
fn session_pair(cookie: &str) -> &str {
    cookie
        .split(';')
        .map(str::trim)
        .find(|pair| !pair.starts_with("XSRF-TOKEN="))
        .unwrap_or_else(|| panic!("no session pair in the cookie header: {cookie}"))
}

/// `POST /login` with the cookies and CSRF header a browser would send (each
/// optional, so the refusal cases can leave one out).
async fn post_login(
    app: &TestApp,
    cookie: Option<&str>,
    csrf_header: Option<(&str, &str)>,
    email: &str,
    password: &str,
) -> TestResponse {
    let mut headers: Vec<(&str, &str)> = Vec::new();
    if let Some(cookie) = cookie {
        headers.push(("cookie", cookie));
    }
    if let Some(header) = csrf_header {
        headers.push(header);
    }
    app.request(
        Method::POST,
        "/login",
        None,
        Some(json!({ "email": email, "password": password })),
        &headers,
    )
    .await
}

/// The full browser login: handshake, then post with the token. Returns the
/// combined cookie header of the authenticated session and its (rotated)
/// token, asserting the happy path.
async fn log_in(app: &TestApp, email: &str) -> (String, String) {
    let (guest_cookie, guest_token) = csrf_handshake(app).await;
    let response = post_login(
        app,
        Some(&guest_cookie),
        Some(("x-xsrf-token", &guest_token)),
        email,
        PASSWORD,
    )
    .await;
    assert!(
        response.status.is_success(),
        "login succeeds ({}): {}",
        response.status,
        response.text
    );
    let xsrf = cookie_pair(&response, "XSRF-TOKEN").unwrap_or_else(|| {
        panic!(
            "login sets the rotated XSRF-TOKEN cookie: {:?}",
            set_cookie_headers(&response)
        )
    });
    let token = cookie_value(&xsrf).to_owned();
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
        .unwrap_or_else(|| panic!("login sets the session cookie: {:?}", set_cookie_headers(&response)));
    (format!("{session}; {xsrf}"), token)
}

/// `POST /logout` with the given cookies and optional CSRF header.
async fn post_logout(app: &TestApp, cookie: &str, csrf_header: Option<(&str, &str)>) -> TestResponse {
    let mut headers: Vec<(&str, &str)> = vec![("cookie", cookie)];
    if let Some(header) = csrf_header {
        headers.push(header);
    }
    app.request(Method::POST, "/logout", None, None, &headers).await
}

async fn get_with_cookie(app: &TestApp, path: &str, cookie: &str) -> TestResponse {
    app.request(Method::GET, path, None, None, &[("cookie", cookie)]).await
}

#[tokio::test]
async fn get_login_emits_a_js_readable_xsrf_cookie_and_a_guest_session() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    let response = app.get("/login").await;
    assert!(
        response.status.is_success(),
        "GET /login succeeds ({}): {}",
        response.status,
        response.text
    );
    // The login page itself: HTML carrying the `Auth/Login` page object.
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(content_type.contains("text/html"), "GET /login is HTML: {content_type}");
    assert!(
        response.text.contains("Auth/Login"),
        "GET /login carries the login page object: {}",
        response.text
    );

    let xsrf = set_cookie_header(&response, "XSRF-TOKEN")
        .unwrap_or_else(|| panic!("GET /login sets XSRF-TOKEN: {:?}", set_cookie_headers(&response)));
    let lowered = xsrf.to_lowercase();
    assert!(
        !lowered.contains("httponly"),
        "JS must read the XSRF-TOKEN cookie, so it is not HttpOnly: {xsrf}"
    );
    assert!(lowered.contains("samesite=lax"), "SameSite=Lax: {xsrf}");
    assert!(lowered.contains("path=/"), "Path=/: {xsrf}");
    assert!(
        !lowered.contains("secure"),
        "no Secure in the testing environment: {xsrf}"
    );
    let token = cookie_value(xsrf.split(';').next().unwrap_or_default());
    assert!(token.len() >= 32, "the token is long enough to be unguessable: {xsrf}");

    // The token belongs to a server-side guest session, whose cookie rides
    // along HttpOnly — and the token is not the session id itself.
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .unwrap_or_else(|| {
            panic!(
                "GET /login sets the guest session cookie: {:?}",
                set_cookie_headers(&response)
            )
        });
    let session_value = cookie_value(session.split(';').next().unwrap_or_default());
    assert!(!session_value.is_empty(), "a valued session cookie: {session}");
    assert_ne!(token, session_value, "the token is not the session id");

    test.cleanup().await;
}

#[tokio::test]
async fn the_xsrf_cookie_is_secure_outside_local_and_testing() {
    let (test, redis) = session_or_skip!();
    // Production with a key configured (64 chars, as `key:generate` writes):
    // sessions run there, and their cookies are Secure.
    let app = test.session_app_in_env_with_key(&redis, "production", &"k".repeat(64));

    let response = app.get("/login").await;
    assert!(
        response.status.is_success(),
        "GET /login succeeds in production with a key ({}): {}",
        response.status,
        response.text
    );
    let xsrf = set_cookie_header(&response, "XSRF-TOKEN")
        .unwrap_or_else(|| panic!("GET /login sets XSRF-TOKEN: {:?}", set_cookie_headers(&response)));
    assert!(
        xsrf.to_lowercase().contains("secure"),
        "the XSRF-TOKEN cookie is Secure outside local/testing: {xsrf}"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn the_token_is_stable_within_a_guest_session() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "stable@example.test", "member").await;

    let (cookie, token) = csrf_handshake(&app).await;

    // Asking again with the guest session keeps the same token (re-setting
    // the cookie with the same value is fine; rotating it is not).
    let again = get_with_cookie(&app, "/login", &cookie).await;
    assert!(
        again.status.is_success(),
        "GET /login again succeeds ({}): {}",
        again.status,
        again.text
    );
    if let Some(pair) = cookie_pair(&again, "XSRF-TOKEN") {
        assert_eq!(cookie_value(&pair), token, "the guest token does not rotate");
    }

    // And the token the guest was issued is the one the server checks: it
    // logs in.
    let response = post_login(
        &app,
        Some(&cookie),
        Some(("x-xsrf-token", &token)),
        "stable@example.test",
        PASSWORD,
    )
    .await;
    assert!(
        response.status.is_success(),
        "login with the guest token succeeds ({}): {}",
        response.status,
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn distinct_guest_sessions_receive_distinct_tokens() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    let (cookie_a, token_a) = csrf_handshake(&app).await;
    let (cookie_b, token_b) = csrf_handshake(&app).await;

    assert_ne!(token_a, token_b, "each session has its own token");
    assert_ne!(
        session_pair(&cookie_a),
        session_pair(&cookie_b),
        "each handshake is its own guest session"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn login_rotates_the_token_and_the_old_one_no_longer_verifies() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "rotates@example.test", "member").await;

    let (guest_cookie, guest_token) = csrf_handshake(&app).await;
    let response = post_login(
        &app,
        Some(&guest_cookie),
        Some(("x-xsrf-token", &guest_token)),
        "rotates@example.test",
        PASSWORD,
    )
    .await;
    assert!(
        response.status.is_success(),
        "login succeeds ({}): {}",
        response.status,
        response.text
    );
    let rotated = cookie_pair(&response, "XSRF-TOKEN").unwrap_or_else(|| {
        panic!(
            "login sets the rotated XSRF-TOKEN cookie: {:?}",
            set_cookie_headers(&response)
        )
    });
    let rotated_token = cookie_value(&rotated).to_owned();
    assert_ne!(rotated_token, guest_token, "login rotates the token");

    let (cookie, token) = log_in(&app, "rotates@example.test").await;
    assert_ne!(token, guest_token);

    // The pre-login token is dead: posting with it is a mismatch, and the
    // handler does not run — the session survives the refused logout.
    let refused = post_logout(&app, &cookie, Some(("x-xsrf-token", &guest_token))).await;
    assert_page_expired(&refused);
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    // The rotated token is the live one.
    let response = post_logout(&app, &cookie, Some(("x-xsrf-token", &token))).await;
    assert!(
        response.status.is_success(),
        "logout with the rotated token succeeds ({}): {}",
        response.status,
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn logout_clears_the_xsrf_cookie_and_invalidates_the_token() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "leaving@example.test", "member").await;
    let (cookie, token) = log_in(&app, "leaving@example.test").await;

    let response = post_logout(&app, &cookie, Some(("x-xsrf-token", &token))).await;
    assert!(
        response.status.is_success(),
        "logout succeeds ({}): {}",
        response.status,
        response.text
    );
    let clearing = set_cookie_header(&response, "XSRF-TOKEN").unwrap_or_else(|| {
        panic!(
            "logout clears the XSRF-TOKEN cookie: {:?}",
            set_cookie_headers(&response)
        )
    });
    let value = cookie_value(clearing.split(';').next().unwrap_or_default());
    let lowered = clearing.to_lowercase();
    assert!(
        value.is_empty() || lowered.contains("max-age=0") || lowered.contains("expires="),
        "the clearing cookie empties or expires it: {clearing}"
    );

    // The invalidated token verifies nothing any more, even presented with
    // the cookies it belonged to.
    let replay = post_logout(&app, &cookie, Some(("x-xsrf-token", &token))).await;
    assert_page_expired(&replay);

    // A fresh handshake over the dead cookies issues a new token, not the
    // invalidated one.
    let again = get_with_cookie(&app, "/login", &cookie).await;
    assert!(
        again.status.is_success(),
        "GET /login after logout succeeds ({}): {}",
        again.status,
        again.text
    );
    let fresh = cookie_pair(&again, "XSRF-TOKEN")
        .unwrap_or_else(|| panic!("GET /login re-issues XSRF-TOKEN: {:?}", set_cookie_headers(&again)));
    assert_ne!(cookie_value(&fresh), token, "the old token stays dead");

    test.cleanup().await;
}

#[tokio::test]
async fn get_login_with_an_authenticated_session_keeps_the_current_token() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "current@example.test", "member").await;
    let (cookie, token) = log_in(&app, "current@example.test").await;

    // The safe endpoint reuses the authenticated session: it must not rotate
    // the token out from under the page that already holds it.
    let response = get_with_cookie(&app, "/login", &cookie).await;
    assert!(
        response.status.is_success(),
        "GET /login while authenticated succeeds ({}): {}",
        response.status,
        response.text
    );
    if let Some(pair) = cookie_pair(&response, "XSRF-TOKEN") {
        assert_eq!(cookie_value(&pair), token, "the current token is kept");
    }
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    let response = post_logout(&app, &cookie, Some(("x-xsrf-token", &token))).await;
    assert!(
        response.status.is_success(),
        "logout with the kept token succeeds ({}): {}",
        response.status,
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn post_login_without_the_token_header_is_419_and_opens_no_session() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "noheader@example.test", "member").await;
    let (guest_cookie, _guest_token) = csrf_handshake(&app).await;

    // Valid credentials, guest cookies, but no token header: refused before
    // the handler, so no authenticated session opens.
    let response = post_login(&app, Some(&guest_cookie), None, "noheader@example.test", PASSWORD).await;
    assert_page_expired(&response);
    get_with_cookie(&app, "/api/users", &guest_cookie)
        .await
        .assert_unauthorized();
    for header in set_cookie_headers(&response) {
        if header.to_lowercase().contains("httponly") {
            let pair = header.split(';').next().unwrap_or_default().trim();
            get_with_cookie(&app, "/api/users", pair).await.assert_unauthorized();
        }
    }

    test.cleanup().await;
}

#[tokio::test]
async fn post_login_without_any_session_is_419() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "nosession@example.test", "member").await;

    // No handshake at all: there is no session token to match, with or
    // without a made-up header.
    let response = post_login(&app, None, None, "nosession@example.test", PASSWORD).await;
    assert_page_expired(&response);

    let forged = "f".repeat(64);
    let response = post_login(
        &app,
        None,
        Some(("x-xsrf-token", &forged)),
        "nosession@example.test",
        PASSWORD,
    )
    .await;
    assert_page_expired(&response);

    test.cleanup().await;
}

#[tokio::test]
async fn post_login_with_a_wrong_token_is_419() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "wrong@example.test", "member").await;
    let (guest_cookie, guest_token) = csrf_handshake(&app).await;

    let wrong = "0".repeat(guest_token.len());
    assert_ne!(wrong, guest_token);
    let response = post_login(
        &app,
        Some(&guest_cookie),
        Some(("x-xsrf-token", &wrong)),
        "wrong@example.test",
        PASSWORD,
    )
    .await;
    assert_page_expired(&response);
    get_with_cookie(&app, "/api/users", &guest_cookie)
        .await
        .assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn a_token_from_another_session_does_not_verify() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "borrowed@example.test", "member").await;
    let (cookie_a, _token_a) = csrf_handshake(&app).await;
    let (_cookie_b, token_b) = csrf_handshake(&app).await;

    // A real token, but of another session: the check is against the token
    // stored in the session the cookies name.
    let response = post_login(
        &app,
        Some(&cookie_a),
        Some(("x-xsrf-token", &token_b)),
        "borrowed@example.test",
        PASSWORD,
    )
    .await;
    assert_page_expired(&response);

    test.cleanup().await;
}

#[tokio::test]
async fn both_token_headers_are_accepted() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "headers@example.test", "member").await;

    // X-XSRF-TOKEN, the header axios sends from the cookie.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = post_login(
        &app,
        Some(&cookie),
        Some(("x-xsrf-token", &token)),
        "headers@example.test",
        PASSWORD,
    )
    .await;
    assert!(
        response.status.is_success(),
        "login with X-XSRF-TOKEN succeeds ({}): {}",
        response.status,
        response.text
    );

    // X-CSRF-TOKEN, the header a page sends from its meta tag.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = post_login(
        &app,
        Some(&cookie),
        Some(("x-csrf-token", &token)),
        "headers@example.test",
        PASSWORD,
    )
    .await;
    assert!(
        response.status.is_success(),
        "login with X-CSRF-TOKEN succeeds ({}): {}",
        response.status,
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn a_valid_token_lets_the_handler_answer() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "handler@example.test", "member").await;
    let (cookie, token) = csrf_handshake(&app).await;

    // Wrong credentials with a valid token reach the handler and answer its
    // usual 422 — the middleware passes, it does not swallow the request.
    let response = post_login(
        &app,
        Some(&cookie),
        Some(("x-xsrf-token", &token)),
        "handler@example.test",
        "wrong",
    )
    .await;
    response.assert_invalid(&["email"]);

    test.cleanup().await;
}

#[tokio::test]
async fn logout_without_the_token_is_419_and_the_session_survives() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "stays@example.test", "member").await;
    let (cookie, token) = log_in(&app, "stays@example.test").await;
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    let refused = post_logout(&app, &cookie, None).await;
    assert_page_expired(&refused);

    // The handler never ran: still authenticated, and a proper logout works.
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();
    let response = post_logout(&app, &cookie, Some(("x-xsrf-token", &token))).await;
    assert!(
        response.status.is_success(),
        "logout with the token succeeds ({}): {}",
        response.status,
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn logout_with_a_wrong_token_is_419_and_the_session_survives() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Csrf User", "stays2@example.test", "member").await;
    let (cookie, token) = log_in(&app, "stays2@example.test").await;

    let wrong = "0".repeat(token.len());
    assert_ne!(wrong, token);
    let refused = post_logout(&app, &cookie, Some(("x-csrf-token", &wrong))).await;
    assert_page_expired(&refused);
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn safe_methods_are_exempt_from_verification() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    // No cookies, no token: safe methods are never a CSRF mismatch.
    let get = app.get("/login").await;
    assert!(
        get.status.is_success(),
        "GET /login without a token succeeds ({}): {}",
        get.status,
        get.text
    );
    let head = app.request(Method::HEAD, "/login", None, None, &[]).await;
    assert!(
        head.status.is_success(),
        "HEAD /login without a token succeeds ({})",
        head.status
    );
    let options = app.request(Method::OPTIONS, "/login", None, None, &[]).await;
    assert_ne!(
        options.status,
        StatusCode::from_u16(419).expect("419 is a status"),
        "OPTIONS is exempt from CSRF verification, whatever else it answers"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn api_mutations_follow_the_sanctum_csrf_rule() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let new_user = |email: &str| {
        json!({
            "name": "Created Without Csrf",
            "email": email,
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        })
    };

    // Bearer-authenticated API writes need no CSRF token.
    app.post("/api/users", Some(&admin.token), new_user("by-bearer@example.test"))
        .await
        .assert_created();

    // A cookie-authenticated one does: the session cookie is ambient
    // authority, so Sanctum-style the mutation must echo the session's
    // token or answer 419 without running the handler.
    let (cookie, token) = log_in(&app, "admin@example.test").await;
    let refused = app
        .request(
            Method::POST,
            "/api/users",
            None,
            Some(new_user("by-cookie@example.test")),
            &[("cookie", &cookie)],
        )
        .await;
    assert_page_expired(&refused);

    // With the token echoed back, the same mutation succeeds.
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user("by-cookie@example.test")),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await
    .assert_created();

    test.cleanup().await;
}
