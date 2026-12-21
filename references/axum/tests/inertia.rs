//! Inertia protocol, shared props, web errors and Sanctum-style CSRF on the
//! `/api` (ADR 0008 phase 3, third slice), at parity with the Laravel for
//! Rust reference: the first visit answers HTML carrying the page object, an
//! `X-Inertia` visit answers the page object as JSON, a stale asset version
//! answers `409` with `X-Inertia-Location`, partial reloads honour
//! `only`/`except`, web mutations redirect `303`, the shared props are the
//! reference's (`auth.user`, `name`, `status`), `403`/`404`/`500` render
//! the `Error` page, web validation redirects back with an `errors` prop
//! while the `/api` keeps its `422`, login/logout redirect for Inertia
//! visits and keep answering JSON for the rest, and a cookie-authenticated
//! `/api`
//! mutation needs the CSRF token a bearer request is exempt from. Gated on
//! `TEST_DATABASE_URL` and `TEST_REDIS_URL` (see `tests/support`).

mod support;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::{
    PASSWORD, TestApp, TestResponse, cookie_pair, csrf_handshake, seed_user, set_cookie_headers, xsrf_token_from_cookie,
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

/// Logs in over the JSON (non-Inertia) contract and returns the combined
/// cookie header of the authenticated session: session pair plus the rotated
/// `XSRF-TOKEN` pair, as a browser would hold them.
async fn log_in(app: &TestApp, email: &str) -> String {
    let (guest_cookie, guest_token) = csrf_handshake(app).await;
    let response = app
        .request(
            Method::POST,
            "/login",
            None,
            Some(json!({ "email": email, "password": PASSWORD })),
            &[("cookie", &guest_cookie), ("x-xsrf-token", &guest_token)],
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
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
        .unwrap_or_else(|| panic!("login sets the session cookie: {:?}", set_cookie_headers(&response)));
    format!("{session}; {xsrf}")
}

/// The headers an Inertia visit carries, beside whatever the caller adds.
const INERTIA: (&str, &str) = ("x-inertia", "true");

/// A request as the Inertia client makes it: `X-Inertia` plus the caller's
/// headers (cookies, CSRF token, partial-reload and version headers).
async fn inertia_request(
    app: &TestApp,
    method: Method,
    path: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> TestResponse {
    let mut all: Vec<(&str, &str)> = vec![INERTIA, ("x-requested-with", "XMLHttpRequest")];
    all.extend_from_slice(headers);
    app.request(method, path, None, body, &all).await
}

async fn inertia_get(app: &TestApp, path: &str, cookie: Option<&str>) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|cookie| vec![("cookie", cookie)]).unwrap_or_default();
    inertia_request(app, Method::GET, path, None, &headers).await
}

/// The page object a response carries, whether it arrived as the JSON body
/// of an Inertia visit or embedded in the HTML of a first visit (the
/// `data-page` attribute, or the JSON script element Inertia v3 uses).
fn page_object(response: &TestResponse) -> Value {
    if let Ok(page) = serde_json::from_str::<Value>(&response.text)
        && page.get("component").is_some()
    {
        return page;
    }
    let html = &response.text;
    if let Some(start) = html.find("data-page=") {
        let rest = &html[start + "data-page=".len()..];
        if let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') {
            let inner = &rest[quote.len_utf8()..];
            if let Some(end) = inner.find(quote) {
                let unescaped = inner[..end]
                    .replace("&quot;", "\"")
                    .replace("&#34;", "\"")
                    .replace("&#39;", "'")
                    .replace("&apos;", "'")
                    .replace("&lt;", "<")
                    .replace("&gt;", ">")
                    .replace("&amp;", "&");
                if let Ok(page) = serde_json::from_str::<Value>(&unescaped) {
                    return page;
                }
            }
        }
        // `<script data-page="app" type="application/json">{...}</script>`
        if let Some(open) = rest.find('>') {
            let inner = &rest[open + 1..];
            if let Some(end) = inner.find("</script>")
                && let Ok(page) = serde_json::from_str::<Value>(inner[..end].trim())
            {
                return page;
            }
        }
    }
    panic!(
        "no page object in the response ({}): {}",
        response.status, response.text
    );
}

/// The page object's invariants, whichever visit carried it: the component,
/// the URL it answers for, a version string and a props object.
fn assert_page(response: &TestResponse, component: &str, url: &str) -> Value {
    let page = page_object(response);
    assert_eq!(page["component"], component, "page object: {page}");
    assert_eq!(page["url"], url, "page object: {page}");
    assert!(page["version"].is_string(), "the page carries a version: {page}");
    assert!(page["props"].is_object(), "the page carries props: {page}");
    page
}

/// An Inertia visit's answer: `200`, JSON, `X-Inertia: true`, and a `Vary`
/// naming `X-Inertia` so caches never mix it with the HTML first visit.
fn assert_inertia_json(response: &TestResponse, component: &str, url: &str) -> Value {
    response.assert_ok();
    assert_eq!(
        response.header("x-inertia"),
        Some("true"),
        "an Inertia answer says so: {:?}",
        response.headers
    );
    let vary = response.header("vary").unwrap_or_default().to_lowercase();
    assert!(vary.contains("x-inertia"), "Vary names X-Inertia: {vary:?}");
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(
        content_type.contains("application/json"),
        "an Inertia answer is JSON: {content_type}"
    );
    assert_page(response, component, url)
}

/// A first visit's answer: `200` HTML with the page object embedded, and no
/// `X-Inertia` response header (that marks the JSON answers).
fn assert_first_visit_html(response: &TestResponse, component: &str, url: &str) -> Value {
    response.assert_ok();
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(
        content_type.contains("text/html"),
        "a first visit is HTML: {content_type} ({})",
        response.text
    );
    assert_ne!(
        response.header("x-inertia"),
        Some("true"),
        "only the JSON answers carry X-Inertia: true"
    );
    assert_page(response, component, url)
}

/// A redirect to `path` (the `Location` may be absolute, as Inertia's are).
fn assert_redirects_to(response: &TestResponse, status: StatusCode, path: &str) {
    response.assert_status(status);
    let location = response
        .header("location")
        .unwrap_or_else(|| panic!("a redirect carries Location: {:?}", response.headers));
    assert!(
        location == path || location.ends_with(path),
        "redirects to {path}: {location}"
    );
}

/// The shared props every page carries, for a guest: no user, the app name,
/// and no flash status.
fn assert_guest_shared_props(page: &Value) {
    let props = &page["props"];
    assert_eq!(props["auth"]["user"], Value::Null, "a guest has no auth.user: {page}");
    assert_eq!(props["name"], "Axum Clean", "the shared name is the app name: {page}");
    assert_eq!(props["status"], Value::Null, "no status flash is shared: {page}");
}

/// The toast a web mutation flashed, wherever the adapter carries flash
/// data: the page object's `flash`, or a `flash`/`toast` prop.
fn flash_toast(page: &Value) -> Option<String> {
    for candidate in [
        &page["flash"]["toast"],
        &page["props"]["flash"]["toast"],
        &page["props"]["toast"],
    ] {
        if let Some(toast) = candidate.as_str() {
            return Some(toast.to_owned());
        }
    }
    None
}

fn new_user(email: &str) -> Value {
    json!({
        "name": "Created From The Web",
        "email": email,
        "password": "a-secure-password-123",
        "password_confirmation": "a-secure-password-123",
    })
}

#[tokio::test]
async fn the_first_visit_answers_html_carrying_the_welcome_page_object() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    let response = app.get("/").await;
    let page = assert_first_visit_html(&response, "Welcome", "/");
    // The shared Welcome page reads this prop, as in the reference.
    let version = page["props"]["laravelVersion"].as_str().unwrap_or_default();
    assert!(!version.is_empty(), "Welcome carries its version prop: {page}");
    assert_guest_shared_props(&page);

    test.cleanup().await;
}

#[tokio::test]
async fn an_inertia_visit_answers_the_page_object_as_json() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    let response = inertia_get(&app, "/", None).await;
    let page = assert_inertia_json(&response, "Welcome", "/");
    assert_guest_shared_props(&page);

    test.cleanup().await;
}

#[tokio::test]
async fn the_login_page_is_the_auth_login_component_and_still_issues_the_csrf_cookie() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    // First visit: HTML, and the guest session's XSRF-TOKEN cookie the CSRF
    // slice issues here keeps riding along.
    let response = app.get("/login").await;
    let page = assert_first_visit_html(&response, "Auth/Login", "/login");
    assert_guest_shared_props(&page);
    assert!(
        cookie_pair(&response, "XSRF-TOKEN").is_some(),
        "GET /login still sets XSRF-TOKEN: {:?}",
        set_cookie_headers(&response)
    );

    let response = inertia_get(&app, "/login", None).await;
    assert_inertia_json(&response, "Auth/Login", "/login");

    test.cleanup().await;
}

#[tokio::test]
async fn a_stale_asset_version_answers_409_with_the_inertia_location() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);

    // The version the server currently serves, learned from a page object.
    let page = assert_inertia_json(&inertia_get(&app, "/", None).await, "Welcome", "/");
    let current = page["version"].as_str().unwrap_or_default().to_owned();

    // The same version visits normally.
    let response = inertia_request(&app, Method::GET, "/", None, &[("x-inertia-version", &current)]).await;
    assert_inertia_json(&response, "Welcome", "/");

    // A stale version is told to make a full visit to the same URL, so the
    // browser reloads the assets: 409 plus X-Inertia-Location.
    let response = inertia_request(
        &app,
        Method::GET,
        "/login",
        None,
        &[("x-inertia-version", "stale-version-from-before-the-deploy")],
    )
    .await;
    response.assert_status(StatusCode::CONFLICT);
    let location = response
        .header("x-inertia-location")
        .unwrap_or_else(|| panic!("409 carries X-Inertia-Location: {:?}", response.headers));
    assert!(
        location == "/login" || location.ends_with("/login"),
        "the location is the visited URL: {location}"
    );

    // The version check is for visits (GET): a mutation carrying a stale
    // version still reaches its handler instead of answering 409.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = inertia_request(
        &app,
        Method::POST,
        "/login",
        Some(json!({ "email": "nobody@example.test", "password": "wrong" })),
        &[
            ("cookie", &cookie),
            ("x-xsrf-token", &token),
            ("x-inertia-version", "stale-version-from-before-the-deploy"),
            ("referer", "/login"),
        ],
    )
    .await;
    assert_ne!(
        response.status,
        StatusCode::CONFLICT,
        "a stale version never 409s a mutation: {}",
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn partial_reloads_return_only_the_requested_props() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&app, "admin@example.test").await;

    // The full visit carries the page props and the shared ones.
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    let props = &page["props"];
    assert!(props["users"]["data"].is_array(), "the paginated users: {page}");
    assert_eq!(props["users"]["total"], 2, "both seeded users: {page}");
    assert!(props["filters"].is_object(), "the filters ride along: {page}");
    assert!(props["auth"]["user"].is_object(), "the shared auth: {page}");

    // `only`: just the requested prop comes back — the shared props stay
    // home unless they are asked for.
    let response = inertia_request(
        &app,
        Method::GET,
        "/users",
        None,
        &[
            ("cookie", &cookie),
            ("x-inertia-partial-component", "Users/Index"),
            ("x-inertia-partial-data", "users"),
        ],
    )
    .await;
    let page = assert_inertia_json(&response, "Users/Index", "/users");
    let props = page["props"].as_object().expect("props object");
    assert!(props.contains_key("users"), "the requested prop: {page}");
    for absent in ["auth", "name", "status", "filters"] {
        assert!(!props.contains_key(absent), "only=users leaves {absent} out: {page}");
    }

    // `except`: everything but the named prop.
    let response = inertia_request(
        &app,
        Method::GET,
        "/users",
        None,
        &[
            ("cookie", &cookie),
            ("x-inertia-partial-component", "Users/Index"),
            ("x-inertia-partial-except", "users"),
        ],
    )
    .await;
    let page = assert_inertia_json(&response, "Users/Index", "/users");
    let props = page["props"].as_object().expect("props object");
    assert!(!props.contains_key("users"), "except=users drops it: {page}");
    assert!(props.contains_key("auth"), "the shared props remain: {page}");
    assert!(props.contains_key("filters"), "the other page props remain: {page}");

    // A partial reload naming another component is not a partial reload of
    // this page: the full props answer.
    let response = inertia_request(
        &app,
        Method::GET,
        "/users",
        None,
        &[
            ("cookie", &cookie),
            ("x-inertia-partial-component", "Welcome"),
            ("x-inertia-partial-data", "users"),
        ],
    )
    .await;
    let page = assert_inertia_json(&response, "Users/Index", "/users");
    assert!(
        page["props"]["auth"].is_object(),
        "a mismatched partial is a full visit: {page}"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn the_users_pages_render_their_components() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&app, "admin@example.test").await;

    let page = assert_inertia_json(
        &inertia_get(&app, "/users/create", Some(&cookie)).await,
        "Users/Create",
        "/users/create",
    );
    assert_eq!(page["props"]["auth"]["user"]["email"], "admin@example.test");

    let edit = format!("/users/{}/edit", member.id);
    let page = assert_inertia_json(&inertia_get(&app, &edit, Some(&cookie)).await, "Users/Edit", &edit);
    assert_eq!(
        page["props"]["user"]["id"],
        member.id.to_string(),
        "the edited user: {page}"
    );
    assert_eq!(page["props"]["user"]["name"], "Member");
    assert_eq!(page["props"]["user"]["email"], "member@example.test");

    test.cleanup().await;
}

#[tokio::test]
async fn guests_are_redirected_from_the_web_pages_to_login() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;

    for path in ["/users", "/users/create", &format!("/users/{}/edit", member.id)] {
        assert_redirects_to(&app.get(path).await, StatusCode::FOUND, "/login");
        // An Inertia visit is redirected the same way, so the client lands
        // on the login page instead of receiving a page it cannot use.
        assert_redirects_to(&inertia_get(&app, path, None).await, StatusCode::FOUND, "/login");
    }

    // And a guest mutation goes to login too, creating nothing.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = inertia_request(
        &app,
        Method::POST,
        "/users",
        Some(new_user("guest-made@example.test")),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/login");

    test.cleanup().await;
}

#[tokio::test]
async fn web_mutations_redirect_303_and_flash_the_toast() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);
    let auth: [(&str, &str); 2] = [("cookie", &cookie), ("x-xsrf-token", &token)];

    // POST: 303 to the index, as Inertia requires after a mutation.
    let response = inertia_request(
        &app,
        Method::POST,
        "/users",
        Some(new_user("web-made@example.test")),
        &auth,
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/users");

    // The toast the reference flashes is shared on the next page, once.
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(
        flash_toast(&page).as_deref(),
        Some("User Created From The Web registered."),
        "the registration toast: {page}"
    );
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(flash_toast(&page), None, "the toast is consumed: {page}");

    // PUT: also 303, never a 302 the client would replay as a PUT.
    let response = inertia_request(
        &app,
        Method::PUT,
        &format!("/users/{}", member.id),
        Some(json!({ "name": "Renamed Member", "email": "member@example.test", "role": "member" })),
        &auth,
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/users");
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(
        flash_toast(&page).as_deref(),
        Some("User Renamed Member updated."),
        "the update toast: {page}"
    );

    // DELETE: 303 as well.
    let response = inertia_request(&app, Method::DELETE, &format!("/users/{}", member.id), None, &auth).await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/users");
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(
        flash_toast(&page).as_deref(),
        Some("User Renamed Member removed."),
        "the removal toast: {page}"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn shared_props_carry_the_authenticated_user() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;

    // Exactly the reference's shape: id, name, email, is_admin — nothing
    // else of the user record leaks into the page.
    let cookie = log_in(&app, "admin@example.test").await;
    let page = assert_inertia_json(&inertia_get(&app, "/", Some(&cookie)).await, "Welcome", "/");
    assert_eq!(
        page["props"]["auth"]["user"],
        json!({
            "id": admin.id.to_string(),
            "name": "Admin",
            "email": "admin@example.test",
            "is_admin": true,
        }),
        "the shared auth.user: {page}"
    );
    assert_eq!(page["props"]["name"], "Axum Clean");
    assert_eq!(page["props"]["status"], Value::Null);
    assert!(
        !page.to_string().contains("$argon2") && !page.to_string().contains("api_token"),
        "no credential material in the page object: {page}"
    );

    let cookie = log_in(&app, "member@example.test").await;
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(
        page["props"]["auth"]["user"],
        json!({
            "id": member.id.to_string(),
            "name": "Member",
            "email": "member@example.test",
            "is_admin": false,
        }),
        "a member's shared auth.user: {page}"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn an_unknown_web_route_renders_the_error_page_with_404() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;

    // Inertia visit: the Error component with its status/message props,
    // under the real 404.
    let response = inertia_get(&app, "/no-such-page", None).await;
    response.assert_not_found();
    assert_eq!(
        response.header("x-inertia"),
        Some("true"),
        "an Inertia answer: {:?}",
        response.headers
    );
    let page = assert_page(&response, "Error", "/no-such-page");
    assert_eq!(page["props"]["error"]["status"], 404, "the error prop: {page}");
    let message = page["props"]["error"]["message"].as_str().unwrap_or_default();
    assert!(!message.is_empty(), "the error carries a message: {page}");

    // First visit: the same page in HTML, still a 404.
    let response = app.get("/no-such-page").await;
    response.assert_not_found();
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(content_type.contains("text/html"), "HTML first visit: {content_type}");
    let page = assert_page(&response, "Error", "/no-such-page");
    assert_eq!(page["props"]["error"]["status"], 404);

    // A page for a user who does not exist is the same Error 404.
    let missing = format!("/users/{}/edit", uuid::Uuid::now_v7());
    let response = inertia_get(&app, &missing, Some(&cookie)).await;
    response.assert_not_found();
    let page = assert_page(&response, "Error", &missing);
    assert_eq!(page["props"]["error"]["status"], 404);

    // The /api keeps its JSON error shape; no Error page there.
    let response = inertia_get(&app, "/api/no-such-resource", Some(&cookie)).await;
    response.assert_not_found();
    assert!(
        response.json().get("component").is_none(),
        "the api answers its own JSON, not a page: {}",
        response.text
    );

    test.cleanup().await;
}

#[tokio::test]
async fn a_forbidden_web_action_renders_the_error_page_with_403() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&app, "member@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    // Registering users is admin-only; a member's web attempt renders the
    // Error page under the real 403, instead of the api's JSON code.
    let response = inertia_request(
        &app,
        Method::POST,
        "/users",
        Some(new_user("member-made@example.test")),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await;
    response.assert_forbidden();
    assert_eq!(
        response.header("x-inertia"),
        Some("true"),
        "an Inertia answer: {:?}",
        response.headers
    );
    let page = assert_page(&response, "Error", "/users");
    assert_eq!(page["props"]["error"]["status"], 403, "the error prop: {page}");
    let message = page["props"]["error"]["message"].as_str().unwrap_or_default();
    assert!(!message.is_empty(), "the error carries a message: {page}");

    test.cleanup().await;
}

#[tokio::test]
async fn a_broken_web_request_renders_the_error_page_with_500() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;

    // Break the table the session guard resolves the signed-in user from:
    // the infrastructure failure is a `500`, and the web answer is the
    // Error page under that status, its cause nowhere in the page.
    test.db
        .execute_unprepared("ALTER TABLE users RENAME TO users_broken")
        .await
        .expect("the scratch table renames");

    let response = inertia_get(&app, "/users", Some(&cookie)).await;
    response.assert_status(StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        response.header("x-inertia"),
        Some("true"),
        "an Inertia answer: {:?}",
        response.headers
    );
    let page = assert_page(&response, "Error", "/users");
    assert_eq!(page["props"]["error"]["status"], 500, "the error prop: {page}");
    assert_eq!(
        page["props"]["error"]["message"], "Server Error",
        "the cause stays in the log: {page}"
    );

    // A first visit gets the same page in HTML, still a 500.
    let response = app
        .request(Method::GET, "/users", None, None, &[("cookie", &cookie)])
        .await;
    response.assert_status(StatusCode::INTERNAL_SERVER_ERROR);
    let content_type = response.header("content-type").unwrap_or_default();
    assert!(content_type.contains("text/html"), "HTML first visit: {content_type}");
    let page = assert_page(&response, "Error", "/users");
    assert_eq!(page["props"]["error"]["status"], 500);

    test.cleanup().await;
}

#[tokio::test]
async fn web_validation_errors_redirect_back_with_the_errors_prop() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    // The form's invalid input goes back to the form: a 303 to the referer,
    // never the api's 422.
    let response = inertia_request(
        &app,
        Method::POST,
        "/users",
        Some(json!({
            "name": "",
            "email": "invalid",
            "password": "short",
            "password_confirmation": "short",
        })),
        &[
            ("cookie", &cookie),
            ("x-xsrf-token", &token),
            ("referer", "/users/create"),
        ],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/users/create");

    // The errors arrive as the `errors` prop the form reads: one message
    // string per field, as the shared pages expect.
    let page = assert_inertia_json(
        &inertia_get(&app, "/users/create", Some(&cookie)).await,
        "Users/Create",
        "/users/create",
    );
    let errors = page["props"]["errors"]
        .as_object()
        .unwrap_or_else(|| panic!("an errors prop: {page}"));
    let mut fields: Vec<&str> = errors.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["email", "name", "password"], "the invalid fields: {page}");
    for (field, message) in errors {
        assert!(
            message.as_str().is_some_and(|message| !message.is_empty()),
            "errors.{field} is a message string: {page}"
        );
    }
    assert_eq!(errors["name"], "The name field is required.");

    // Shown once: the next visit's errors are empty again.
    let page = assert_inertia_json(
        &inertia_get(&app, "/users/create", Some(&cookie)).await,
        "Users/Create",
        "/users/create",
    );
    let errors = &page["props"]["errors"];
    assert!(
        errors.is_null() || errors.as_object().is_some_and(|errors| errors.is_empty()),
        "the errors are consumed: {page}"
    );

    test.cleanup().await;
}

#[tokio::test]
async fn api_validation_stays_422_json_even_for_inertia_visits() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let invalid = json!({
        "name": "",
        "email": "invalid",
        "password": "short",
        "password_confirmation": "short",
    });

    app.post("/api/users", Some(&admin.token), invalid.clone())
        .await
        .assert_invalid(&["name", "email", "password"]);

    // The Inertia headers do not turn the api into a web form.
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);
    let response = inertia_request(
        &app,
        Method::POST,
        "/api/users",
        Some(invalid),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await;
    response.assert_invalid(&["name", "email", "password"]);

    test.cleanup().await;
}

#[tokio::test]
async fn inertia_login_redirects_303_to_the_users_page() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "session@example.test", "member").await;

    let (guest_cookie, guest_token) = csrf_handshake(&app).await;
    let response = inertia_request(
        &app,
        Method::POST,
        "/login",
        Some(json!({ "email": "session@example.test", "password": PASSWORD })),
        &[("cookie", &guest_cookie), ("x-xsrf-token", &guest_token)],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/users");

    // The session opened all the same, with its rotated CSRF cookie.
    let xsrf = cookie_pair(&response, "XSRF-TOKEN")
        .unwrap_or_else(|| panic!("login sets the rotated XSRF-TOKEN: {:?}", set_cookie_headers(&response)));
    assert_ne!(support::cookie_value(&xsrf), guest_token, "login rotates the token");
    let session = set_cookie_headers(&response)
        .into_iter()
        .find(|header| header.to_lowercase().contains("httponly") && !header.starts_with("XSRF-TOKEN="))
        .map(|header| header.split(';').next().unwrap_or_default().trim().to_owned())
        .unwrap_or_else(|| panic!("login sets the session cookie: {:?}", set_cookie_headers(&response)));
    let cookie = format!("{session}; {xsrf}");
    let page = assert_inertia_json(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        "Users/Index",
        "/users",
    );
    assert_eq!(page["props"]["auth"]["user"]["email"], "session@example.test");

    test.cleanup().await;
}

#[tokio::test]
async fn inertia_login_failures_redirect_back_with_the_errors_prop() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "session@example.test", "member").await;

    // Wrong credentials: back to the login form with the same message the
    // JSON contract puts in its 422, and no session opened.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = inertia_request(
        &app,
        Method::POST,
        "/login",
        Some(json!({ "email": "session@example.test", "password": "wrong" })),
        &[("cookie", &cookie), ("x-xsrf-token", &token), ("referer", "/login")],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/login");
    let page = assert_inertia_json(
        &inertia_request(&app, Method::GET, "/login", None, &[("cookie", &cookie)]).await,
        "Auth/Login",
        "/login",
    );
    assert_eq!(
        page["props"]["errors"]["email"], "These credentials do not match our records.",
        "the credential error: {page}"
    );
    assert_redirects_to(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        StatusCode::FOUND,
        "/login",
    );

    // Missing input names both fields, still by redirect.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = inertia_request(
        &app,
        Method::POST,
        "/login",
        Some(json!({})),
        &[("cookie", &cookie), ("x-xsrf-token", &token), ("referer", "/login")],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/login");
    let page = assert_inertia_json(
        &inertia_request(&app, Method::GET, "/login", None, &[("cookie", &cookie)]).await,
        "Auth/Login",
        "/login",
    );
    let errors = page["props"]["errors"]
        .as_object()
        .unwrap_or_else(|| panic!("an errors prop: {page}"));
    let mut fields: Vec<&str> = errors.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(fields, ["email", "password"], "the invalid fields: {page}");

    test.cleanup().await;
}

#[tokio::test]
async fn non_inertia_login_keeps_answering_json() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "session@example.test", "member").await;

    // The fatia-1 contract survives beside Inertia: no X-Inertia header, no
    // redirect — a JSON 2xx, and the 422 shape for bad credentials.
    let (cookie, token) = csrf_handshake(&app).await;
    let response = app
        .request(
            Method::POST,
            "/login",
            None,
            Some(json!({ "email": "session@example.test", "password": "wrong" })),
            &[("cookie", &cookie), ("x-xsrf-token", &token)],
        )
        .await;
    response.assert_invalid(&["email"]);

    let cookie = log_in(&app, "session@example.test").await;
    app.request(Method::GET, "/api/users", None, None, &[("cookie", &cookie)])
        .await
        .assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn inertia_logout_redirects_303_to_login_and_ends_the_session() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "leaving@example.test", "member").await;
    let cookie = log_in(&app, "leaving@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    let response = inertia_request(
        &app,
        Method::POST,
        "/logout",
        None,
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await;
    assert_redirects_to(&response, StatusCode::SEE_OTHER, "/login");

    // The session ended server-side, exactly as the JSON logout ends it.
    assert_redirects_to(
        &inertia_get(&app, "/users", Some(&cookie)).await,
        StatusCode::FOUND,
        "/login",
    );
    app.request(Method::GET, "/api/users", None, None, &[("cookie", &cookie)])
        .await
        .assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn non_inertia_logout_keeps_answering_json() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Session User", "leaving@example.test", "member").await;
    let cookie = log_in(&app, "leaving@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    let response = app
        .request(
            Method::POST,
            "/logout",
            None,
            None,
            &[("cookie", &cookie), ("x-xsrf-token", &token)],
        )
        .await;
    assert!(
        response.status.is_success(),
        "logout answers 2xx, not a redirect ({}): {}",
        response.status,
        response.text
    );
    app.request(Method::GET, "/api/users", None, None, &[("cookie", &cookie)])
        .await
        .assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn a_cookie_authenticated_api_mutation_without_the_csrf_token_is_419() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    // Sanctum-style: the session cookie authenticates the /api, so its
    // mutations need the token echoed back, like the web routes do.
    let response = app
        .request(
            Method::POST,
            "/api/users",
            None,
            Some(new_user("sanctum@example.test")),
            &[("cookie", &cookie)],
        )
        .await;
    assert_page_expired(&response);

    let response = app
        .request(
            Method::PUT,
            &format!("/api/users/{}", member.id),
            None,
            Some(json!({ "name": "Renamed", "email": "member@example.test", "role": "member" })),
            &[("cookie", &cookie)],
        )
        .await;
    assert_page_expired(&response);

    let response = app
        .request(
            Method::DELETE,
            &format!("/api/users/{}", member.id),
            None,
            None,
            &[("cookie", &cookie)],
        )
        .await;
    assert_page_expired(&response);

    // None of the refused handlers ran: the member is untouched and the
    // refused registration's email is still free.
    let response = app
        .request(
            Method::POST,
            "/api/users",
            None,
            Some(new_user("sanctum@example.test")),
            &[("cookie", &cookie), ("x-xsrf-token", &token)],
        )
        .await;
    response.assert_created();

    test.cleanup().await;
}

#[tokio::test]
async fn a_cookie_authenticated_api_mutation_with_the_csrf_token_succeeds() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    // X-XSRF-TOKEN, the header axios sends from the cookie.
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user("by-xsrf-header@example.test")),
        &[("cookie", &cookie), ("x-xsrf-token", &token)],
    )
    .await
    .assert_created();

    // X-CSRF-TOKEN verifies the same token, as on the web routes.
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user("by-csrf-header@example.test")),
        &[("cookie", &cookie), ("x-csrf-token", &token)],
    )
    .await
    .assert_created();

    test.cleanup().await;
}

#[tokio::test]
async fn a_wrong_csrf_token_on_a_cookie_api_mutation_is_419() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;
    let token = xsrf_token_from_cookie(&cookie);

    let wrong = "0".repeat(token.len());
    assert_ne!(wrong, token);
    let response = app
        .request(
            Method::POST,
            "/api/users",
            None,
            Some(new_user("wrong-token@example.test")),
            &[("cookie", &cookie), ("x-xsrf-token", &wrong)],
        )
        .await;
    assert_page_expired(&response);

    // Another session's real token does not verify either.
    let (_guest_cookie, guest_token) = csrf_handshake(&app).await;
    let response = app
        .request(
            Method::POST,
            "/api/users",
            None,
            Some(new_user("borrowed-token@example.test")),
            &[("cookie", &cookie), ("x-xsrf-token", &guest_token)],
        )
        .await;
    assert_page_expired(&response);

    test.cleanup().await;
}

#[tokio::test]
async fn bearer_api_mutations_are_exempt_from_csrf() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    // A bearer token is not ambient authority, so no CSRF token is asked.
    app.post("/api/users", Some(&admin.token), new_user("by-bearer@example.test"))
        .await
        .assert_created();

    // Even beside a session cookie: presenting the bearer token is what
    // authenticates the request, and it stays exempt.
    let cookie = log_in(&app, "admin@example.test").await;
    app.request(
        Method::POST,
        "/api/users",
        Some(&admin.token),
        Some(new_user("bearer-beside-cookie@example.test")),
        &[("cookie", &cookie)],
    )
    .await
    .assert_created();

    test.cleanup().await;
}

#[tokio::test]
async fn safe_api_methods_and_guests_are_outside_the_sanctum_check() {
    let (test, redis) = session_or_skip!();
    let app = test.session_app(&redis);
    seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let cookie = log_in(&app, "admin@example.test").await;

    // Safe methods never need the token, cookie or not.
    app.request(Method::GET, "/api/users", None, None, &[("cookie", &cookie)])
        .await
        .assert_ok();

    // A guest mutation is unauthenticated, not a CSRF mismatch: the check
    // guards cookie-authenticated requests, it does not replace auth.
    app.post("/api/users", None, new_user("guest@example.test"))
        .await
        .assert_unauthorized();

    // A bogus session cookie authenticates nobody, so it is 401 too.
    app.request(
        Method::POST,
        "/api/users",
        None,
        Some(new_user("bogus@example.test")),
        &[("cookie", "session=bogus")],
    )
    .await
    .assert_unauthorized();

    test.cleanup().await;
}
