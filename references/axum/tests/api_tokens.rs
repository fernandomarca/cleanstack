//! Issuing and revoking API tokens, mirroring the Laravel for Rust reference's suite:
//! credentials exchange for a token shown once, a new token replaces the previous one,
//! revocation works, and repeated failures are throttled.

mod support;

use axum::http::StatusCode;
use serde_json::json;
use support::{PASSWORD, TestResponse, seed_user};

fn token_from(response: &TestResponse) -> String {
    response.json()["token"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_token_is_issued_for_valid_credentials_and_can_be_used() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    seed_user(&test.db, "Api User", "api@example.test", "member").await;

    let response = app
        .post(
            "/api/tokens",
            None,
            json!({ "email": "API@example.test", "password": PASSWORD }),
        )
        .await;
    response.assert_created();
    let token = token_from(&response);
    assert_eq!(token.len(), 40, "the reference issues 40-character tokens");

    app.get_as("/api/users", &token).await.assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn wrong_credentials_do_not_issue_a_token() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    seed_user(&test.db, "Api User", "api@example.test", "member").await;

    app.post(
        "/api/tokens",
        None,
        json!({ "email": "api@example.test", "password": "wrong" }),
    )
    .await
    .assert_invalid(&["email"]);

    test.cleanup().await;
}

#[tokio::test]
async fn issuing_a_new_token_invalidates_the_previous_one() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    seed_user(&test.db, "Api User", "api@example.test", "member").await;
    let credentials = json!({ "email": "api@example.test", "password": PASSWORD });

    let first = token_from(&app.post("/api/tokens", None, credentials.clone()).await);
    let second = token_from(&app.post("/api/tokens", None, credentials).await);

    app.get_as("/api/users", &first).await.assert_unauthorized();
    app.get_as("/api/users", &second).await.assert_ok();

    test.cleanup().await;
}

#[tokio::test]
async fn a_token_can_be_revoked() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    seed_user(&test.db, "Api User", "api@example.test", "member").await;

    let token = token_from(
        &app.post(
            "/api/tokens",
            None,
            json!({ "email": "api@example.test", "password": PASSWORD }),
        )
        .await,
    );

    app.delete("/api/tokens", Some(&token)).await.assert_no_content();
    app.get_as("/api/users", &token).await.assert_unauthorized();
    app.delete("/api/tokens", None).await.assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn repeated_failures_are_throttled() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    seed_user(&test.db, "Api User", "api@example.test", "member").await;
    let wrong = json!({ "email": "api@example.test", "password": "wrong" });

    for _ in 0..5 {
        app.post("/api/tokens", None, wrong.clone())
            .await
            .assert_invalid(&["email"]);
    }

    let response = app
        .post(
            "/api/tokens",
            None,
            json!({ "email": "api@example.test", "password": PASSWORD }),
        )
        .await;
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
async fn an_unknown_email_gets_the_same_error_as_a_wrong_password() {
    let test = crate::test_db_or_skip!();
    let app = test.app();

    let response = app
        .post(
            "/api/tokens",
            None,
            json!({ "email": "nobody@example.test", "password": "anything" }),
        )
        .await;
    response.assert_invalid(&["email"]);
    assert_eq!(
        response.json()["errors"]["email"][0],
        "These credentials do not match our records."
    );

    test.cleanup().await;
}
