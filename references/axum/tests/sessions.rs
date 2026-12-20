//! Session login and logout at the HTTP edge (ADR 0008 phase 3, first slice),
//! mirroring the Laravel for Rust reference's web session behaviour in this edge's
//! JSON shapes: valid credentials open a server-side session in Redis and answer
//! with its cookie, the cookie authenticates as the same `Actor` a bearer token
//! does, logout ends the session server-side, and failures look exactly like the
//! token endpoint's — same `422` fields, same lockout, same `503` without a
//! database. Gated on `TEST_DATABASE_URL` and `TEST_REDIS_URL` (see
//! `tests/support`); the missing-database answers need neither and always run.

mod support;

use axum::http::{Method, StatusCode};
use serde_json::json;
use support::{
    PASSWORD, TestApp, TestResponse, cookie_pair, csrf_handshake, seed_user, seed_user_with_hash, set_cookie_headers,
    xsrf_token_from_cookie,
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

/// The `name=value` pair of the session `Set-Cookie` a response carries,
/// ready to send back as a `Cookie` header: the `HttpOnly` one, not the
/// JS-readable `XSRF-TOKEN`. The cookie's name is the session store's choice;
/// what matters is that it is set, `HttpOnly`, and authenticates.
fn session_cookie(response: &TestResponse) -> String {
    let header = set_cookie_headers(response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .unwrap_or_else(|| {
            panic!(
                "no session cookie set ({}): {} ({:?})",
                response.status,
                response.text,
                set_cookie_headers(response)
            )
        });
    let pair = header.split(';').next().unwrap_or_default().trim();
    let (name, value) = pair.split_once('=').unwrap_or_default();
    assert!(
        !name.is_empty() && !value.is_empty(),
        "a named, valued cookie: {header}"
    );
    pair.to_owned()
}

/// `POST /login` the way a browser posts it since the CSRF slice: handshake
/// for the guest session and its token, then post echoing the token.
async fn post_login(app: &TestApp, email: &str, password: &str) -> TestResponse {
    post_login_body(app, json!({ "email": email, "password": password })).await
}

/// `post_login` with a body of the caller's shaping, for the validation cases.
async fn post_login_body(app: &TestApp, body: serde_json::Value) -> TestResponse {
    let (cookie, token) = csrf_handshake(app).await;
    app.request(
        Method::POST,
        "/login",
        None,
        Some(body),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await
}

/// Logs in and returns the combined cookie header of the authenticated
/// session (session pair plus the rotated `XSRF-TOKEN` pair), asserting the
/// happy path.
async fn log_in(app: &TestApp, email: &str, password: &str) -> String {
    let response = post_login(app, email, password).await;
    assert!(
        response.status.is_success(),
        "login succeeds ({}): {}",
        response.status,
        response.text
    );
    assert!(
        !response.text.contains(password) && !response.text.contains("$argon2"),
        "the login answer leaks no credential material: {}",
        response.text
    );
    let xsrf = cookie_pair(&response, "XSRF-TOKEN").unwrap_or_else(|| {
        panic!(
            "login sets the rotated XSRF-TOKEN cookie: {:?}",
            set_cookie_headers(&response)
        )
    });
    format!("{}; {xsrf}", session_cookie(&response))
}

/// `POST /logout` echoing the token inside the combined cookie header
/// `log_in` returned, as a browser would.
async fn log_out(app: &TestApp, cookie: &str) -> TestResponse {
    let token = xsrf_token_from_cookie(cookie);
    app.request(
        Method::POST,
        "/logout",
        None,
        None,
        &[("cookie", cookie), ("x-xsrf-token", &token)],
    )
    .await
}

async fn get_with_cookie(app: &TestApp, path: &str, cookie: &str) -> TestResponse {
    app.request(Method::GET, path, None, None, &[("cookie", cookie)]).await
}

#[tokio::test]
async fn valid_credentials_open_a_session_that_authenticates() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "session@example.test", "member").await;

    // The email is case-insensitive, as in the reference.
    let cookie = log_in(&app, "Session@Example.Test", PASSWORD).await;

    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn wrong_credentials_open_no_session_and_reveal_nothing() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "session@example.test", "member").await;

    let wrong_password = post_login(&app, "session@example.test", "wrong").await;
    wrong_password.assert_invalid(&["email"]);
    assert_eq!(
        wrong_password.json()["errors"]["email"][0],
        "These credentials do not match our records."
    );

    // An unknown email answers identically, so the endpoint cannot be used to
    // enumerate accounts.
    let unknown_email = post_login(&app, "nobody@example.test", "anything").await;
    unknown_email.assert_invalid(&["email"]);
    assert_eq!(unknown_email.json(), wrong_password.json());

    // Whatever session cookie a failed login may set, it does not authenticate.
    for response in [&wrong_password, &unknown_email] {
        let has_session_cookie = set_cookie_headers(response)
            .into_iter()
            .any(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="));
        if has_session_cookie {
            let cookie = session_cookie(response);
            get_with_cookie(&app, "/api/users", &cookie).await.assert_unauthorized();
        }
    }

    test.cleanup().await;
}

#[tokio::test]
async fn login_input_is_validated_like_the_rest_of_the_edge() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    post_login_body(&app, json!({}))
        .await
        .assert_invalid(&["email", "password"]);
    post_login_body(&app, json!({ "password": PASSWORD }))
        .await
        .assert_invalid(&["email"]);
    post_login_body(&app, json!({ "email": "not-an-email", "password": PASSWORD }))
        .await
        .assert_invalid(&["email"]);
    post_login_body(&app, json!({ "email": "session@example.test" }))
        .await
        .assert_invalid(&["password"]);

    test.cleanup().await;
}

#[tokio::test]
async fn repeated_login_failures_are_throttled() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "throttled@example.test", "member").await;
    let wrong = json!({ "email": "throttled@example.test", "password": "wrong" });

    for _ in 0..5 {
        post_login_body(&app, wrong.clone()).await.assert_invalid(&["email"]);
    }

    // The sixth attempt is refused even with the right password, like the
    // reference's five-per-minute lockout by email and IP.
    let response = post_login(&app, "throttled@example.test", PASSWORD).await;
    response
        .assert_status(StatusCode::TOO_MANY_REQUESTS)
        .assert_json_path("message", "Too Many Attempts.");
    assert!(
        response.header("retry-after").is_some(),
        "the lockout says when to retry"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn a_successful_login_clears_the_failure_counter() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "forgiven@example.test", "member").await;
    let wrong = json!({ "email": "forgiven@example.test", "password": "wrong" });

    for _ in 0..4 {
        post_login_body(&app, wrong.clone()).await.assert_invalid(&["email"]);
    }
    log_in(&app, "forgiven@example.test", PASSWORD).await;
    // Four more failures stay under the limit only if the success reset it.
    for _ in 0..4 {
        post_login_body(&app, wrong.clone()).await.assert_invalid(&["email"]);
    }
    log_in(&app, "forgiven@example.test", PASSWORD).await;

    test.cleanup().await;
}

#[tokio::test]
async fn logout_ends_the_session_server_side_and_clears_the_cookie() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "leaving@example.test", "member").await;
    let cookie = log_in(&app, "leaving@example.test", PASSWORD).await;
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    let response = log_out(&app, &cookie).await;
    assert!(
        response.status.is_success(),
        "logout succeeds ({}): {}",
        response.status,
        response.text
    );
    // The answer clears the cookie it was given.
    let name = cookie.split('=').next().unwrap_or_default();
    let clearing = response
        .headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|header| header.starts_with(&format!("{name}=")));
    let clearing = clearing.unwrap_or_else(|| panic!("logout clears the cookie: {:?}", response.headers));
    let lowered = clearing.to_lowercase();
    let value = clearing
        .split(';')
        .next()
        .unwrap_or_default()
        .split_once('=')
        .map(|(_, v)| v)
        .unwrap_or_default();
    assert!(
        value.is_empty() || lowered.contains("max-age=0") || lowered.contains("expires="),
        "the clearing cookie empties or expires it: {clearing}"
    );

    // And the old cookie no longer authenticates: the session ended in the
    // store, not only in the browser.
    get_with_cookie(&app, "/api/users", &cookie).await.assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn the_session_actor_carries_the_users_role_like_a_token_does() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let new_user = json!({
        "name": "Created By Session",
        "email": "created@example.test",
        "password": "a-secure-password-123",
        "password_confirmation": "a-secure-password-123",
    });

    // A member's session reads but cannot register users: authorization stays
    // in the use cases, fed by the session's actor. The mutations echo the
    // session's CSRF token, as a cookie-authenticated `/api` write must
    // since the Sanctum check.
    let member_cookie = log_in(&app, "member@example.test", PASSWORD).await;
    let member_token = xsrf_token_from_cookie(&member_cookie);
    get_with_cookie(&app, "/api/users", &member_cookie).await.assert_ok();
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user.clone()),
        &[("cookie", &member_cookie), ("x-xsrf-token", &member_token)],
    )
    .await
    .assert_forbidden()
    .assert_json_path("code", "forbidden");

    let admin_cookie = log_in(&app, "admin@example.test", PASSWORD).await;
    let admin_token = xsrf_token_from_cookie(&admin_cookie);
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user),
        &[("cookie", &admin_cookie), ("x-xsrf-token", &admin_token)],
    )
    .await
    .assert_created();

    test.cleanup().await;
}

#[tokio::test]
async fn no_session_a_bogus_session_and_a_tampered_cookie_are_unauthenticated() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "guarded@example.test", "member").await;

    app.get("/api/users")
        .await
        .assert_unauthorized()
        .assert_json_path("message", "Unauthenticated.");

    let cookie = log_in(&app, "guarded@example.test", PASSWORD).await;
    // The session pair alone, without the XSRF-TOKEN pair beside it.
    let session_pair = cookie.split(';').next().unwrap_or_default().trim();
    let (name, value) = session_pair.split_once('=').unwrap();

    get_with_cookie(&app, "/api/users", &format!("{name}=bogus"))
        .await
        .assert_unauthorized();

    // One flipped character in the cookie's value is enough to lose the
    // session: the value is signed or an unguessable store key, never trusted
    // as presented.
    let mut tampered: Vec<char> = value.chars().collect();
    let middle = tampered.len() / 2;
    tampered[middle] = if tampered[middle] == 'a' { 'b' } else { 'a' };
    let tampered: String = tampered.into_iter().collect();
    get_with_cookie(&app, "/api/users", &format!("{name}={tampered}"))
        .await
        .assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn a_removed_users_session_no_longer_authenticates() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let user = seed_user(&test.db, "Session User", "removed@example.test", "member").await;
    let cookie = log_in(&app, "removed@example.test", PASSWORD).await;
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();

    test.db
        .execute_unprepared(&format!("DELETE FROM users WHERE id = '{}'", user.id))
        .await
        .expect("the user is removed");

    get_with_cookie(&app, "/api/users", &cookie).await.assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn the_bearer_token_path_still_works_beside_sessions() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let user = seed_user(&test.db, "Session User", "both@example.test", "member").await;

    app.get_as("/api/users", &user.token).await.assert_ok();
    let cookie = log_in(&app, "both@example.test", PASSWORD).await;
    get_with_cookie(&app, "/api/users", &cookie).await.assert_ok();
    app.get_as("/api/users", &user.token).await.assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn a_registered_password_is_stored_as_argon2id_and_logs_in_against_the_hash() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    app.post(
        "/api/users",
        Some(&admin.token),
        json!({
            "name": "Registered",
            "email": "registered@example.test",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }),
    )
    .await
    .assert_created();

    // Stored only as an Argon2id hash, never the password itself. Asserted in
    // SQL so the suite needs no query API of its own.
    test.db
        .execute_unprepared(
            "DO $$ BEGIN \
             IF NOT EXISTS (SELECT 1 FROM users WHERE email = 'registered@example.test' \
                            AND password LIKE '$argon2id$%' \
                            AND password <> 'a-secure-password-123') THEN \
                 RAISE EXCEPTION 'the stored password is not an argon2id hash'; \
             END IF; END $$",
        )
        .await
        .expect("the stored password is an argon2id hash");

    // The hash made at registration verifies at login; a wrong password does not.
    log_in(&app, "registered@example.test", "a-secure-password-123").await;
    post_login(&app, "registered@example.test", "a-secure-password-124")
        .await
        .assert_invalid(&["email"]);

    test.cleanup().await;
}

#[tokio::test]
async fn a_plaintext_stored_password_never_authenticates() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    // A row whose password column holds the password itself, as a legacy or
    // corrupted record might: login verifies against a hash, so even the
    // exact stored text must not sign in.
    seed_user_with_hash(&test.db, "Legacy", "legacy@example.test", "member", PASSWORD).await;

    post_login(&app, "legacy@example.test", PASSWORD)
        .await
        .assert_invalid(&["email"]);

    test.cleanup().await;
}

#[tokio::test]
async fn without_an_app_key_sessions_are_unavailable_outside_local_environments() {
    let (test, redis) = session_or_skip!();
    seed_user(&test.db, "Session User", "keyless@example.test", "member").await;

    // No APP_KEY is configured for this application (the support config sets
    // none). In production that must be explicit — sessions answer 503 with a
    // stable code — never a silently weak or ephemeral signing key. Posted
    // without a CSRF handshake on purpose: a keyless application cannot issue
    // a token either, so the 503 is the answer either way.
    let app = test.session_app_in_env(&redis, "production");
    let response = app
        .post(
            "/login",
            None,
            json!({ "email": "keyless@example.test", "password": PASSWORD }),
        )
        .await;
    response.assert_status(StatusCode::SERVICE_UNAVAILABLE);
    assert!(
        response.json()["code"].as_str().is_some_and(|code| !code.is_empty()),
        "a stable code names the refusal: {}",
        response.text
    );

    // The testing environment the suites run in needs no key ceremony: the
    // same credentials open a session there.
    let app = test.session_app(&redis);
    log_in(&app, "keyless@example.test", PASSWORD).await;

    test.cleanup().await;
}

#[tokio::test]
async fn session_endpoints_answer_503_without_a_database() {
    let app = TestApp::without_database("testing");

    // Posted without a CSRF handshake: with no database the endpoints answer
    // their 503 rather than a CSRF mismatch.

    app.post(
        "/login",
        None,
        json!({ "email": "session@example.test", "password": PASSWORD }),
    )
    .await
    .assert_status(StatusCode::SERVICE_UNAVAILABLE)
    .assert_json_path("code", "database_unavailable");

    app.request(Method::POST, "/logout", None, None, &[("cookie", "session=whatever")])
        .await
        .assert_status(StatusCode::SERVICE_UNAVAILABLE)
        .assert_json_path("code", "database_unavailable");
}
