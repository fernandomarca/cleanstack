//! The edge answers without a database: health and version say so, the routes that
//! need the database answer `503` with a stable code, and the docs follow the
//! environment (ADR 0006).

mod support;

use axum::http::{Method, StatusCode};
use support::TestApp;

#[tokio::test]
async fn health_answers_without_a_database() {
    let response = TestApp::without_database("testing").get("/api/health").await;
    response.assert_ok().assert_json_path("status", "ok");
    response.assert_json_path("database", "not configured");
}

#[tokio::test]
async fn the_api_reports_axums_version() {
    let response = TestApp::without_database("testing").get("/api/version").await;
    response.assert_ok();
    assert!(
        response.json()["axum"].as_str().is_some_and(|v| v.starts_with("0.8")),
        "{}",
        response.text
    );
}

#[tokio::test]
async fn routes_that_need_the_database_answer_503_without_one() {
    let app = TestApp::without_database("testing");
    for (method, path) in [
        (Method::GET, "/api/users"),
        (Method::POST, "/api/tokens"),
        (Method::DELETE, "/api/tokens"),
    ] {
        let body = (method == Method::POST)
            .then(|| serde_json::json!({ "email": "jane@example.com", "password": "test-password" }));
        let response = app.request(method, path, Some("any-token"), body, &[]).await;
        response
            .assert_status(StatusCode::SERVICE_UNAVAILABLE)
            .assert_json_path("code", "database_unavailable");
    }
}

#[tokio::test]
async fn unknown_routes_and_methods_answer_json() {
    let app = TestApp::without_database("testing");
    app.get("/api/nope")
        .await
        .assert_not_found()
        .assert_json_path("message", "Not Found");
    app.request(Method::PATCH, "/api/version", None, None, &[])
        .await
        .assert_status(StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn correlation_ids_are_echoed_and_generated() {
    let app = TestApp::without_database("testing");
    let response = app
        .request(
            Method::GET,
            "/api/health",
            None,
            None,
            &[("x-request-id", "req-correlation-1")],
        )
        .await;
    assert_eq!(response.header("x-request-id"), Some("req-correlation-1"));

    let response = app.get("/api/health").await;
    let generated = response.header("x-request-id").expect("a generated id is echoed");
    assert!(!generated.is_empty());
}

#[tokio::test]
async fn cors_covers_the_api() {
    let app = TestApp::without_database("testing");
    let preflight = app
        .request(
            Method::OPTIONS,
            "/api/users",
            None,
            None,
            &[
                ("origin", "https://example.com"),
                ("access-control-request-method", "POST"),
                ("access-control-request-headers", "authorization, content-type"),
            ],
        )
        .await;
    preflight.assert_no_content();
    assert_eq!(preflight.header("access-control-allow-origin"), Some("*"));
    assert_eq!(preflight.header("access-control-allow-methods"), Some("POST"));

    let response = app
        .request(
            Method::GET,
            "/api/health",
            None,
            None,
            &[("origin", "https://example.com")],
        )
        .await;
    assert_eq!(response.header("access-control-allow-origin"), Some("*"));
}
