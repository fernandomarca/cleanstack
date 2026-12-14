use infrastructure::identity::UserModel;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

fn token_from(response: &TestResponse) -> String {
    response.json()["token"].as_str().unwrap().to_owned()
}

async fn user() -> UserModel {
    create!(UserModel::factory() { email: "api@example.test", password: "test-password" })
        .await
        .unwrap()
}

#[laravel::test]
async fn a_token_is_issued_for_valid_credentials_and_can_be_used(app: Application) {
    user().await;

    let response = app
        .post("/api/tokens")
        .json(json!({ "email": "API@example.test", "password": "test-password" }))
        .await;

    response.assert_created();
    let token = token_from(&response);

    app.get("/api/users").token(&token).await.assert_ok();
}

#[laravel::test]
async fn wrong_credentials_do_not_issue_a_token(app: Application) {
    user().await;

    app.post("/api/tokens")
        .json(json!({ "email": "api@example.test", "password": "wrong" }))
        .await
        .assert_invalid(&["email"]);
}

#[laravel::test]
async fn issuing_a_new_token_invalidates_the_previous_one(app: Application) {
    user().await;
    let credentials = json!({ "email": "api@example.test", "password": "test-password" });

    let first = token_from(&app.post("/api/tokens").json(credentials.clone()).await);
    let second = token_from(&app.post("/api/tokens").json(credentials).await);

    app.get("/api/users").token(&first).await.assert_unauthorized();
    app.get("/api/users").token(&second).await.assert_ok();
}

#[laravel::test]
async fn a_token_can_be_revoked(app: Application) {
    user().await;

    let token = token_from(
        &app.post("/api/tokens")
            .json(json!({ "email": "api@example.test", "password": "test-password" }))
            .await,
    );

    app.delete("/api/tokens").token(&token).await.assert_no_content();

    app.get("/api/users").token(&token).await.assert_unauthorized();
}

#[laravel::test]
async fn repeated_failures_are_throttled(app: Application) {
    user().await;
    let wrong = json!({ "email": "api@example.test", "password": "wrong" });

    for _ in 0..5 {
        app.post("/api/tokens")
            .json(wrong.clone())
            .await
            .assert_invalid(&["email"]);
    }

    app.post("/api/tokens")
        .json(json!({ "email": "api@example.test", "password": "test-password" }))
        .await
        .assert_too_many_requests();
}

#[laravel::test]
async fn an_unknown_email_gets_the_same_error_as_a_wrong_password(app: Application) {
    app.post("/api/tokens")
        .json(json!({ "email": "nobody@example.test", "password": "anything" }))
        .await
        .assert_invalid_messages(&[("email", "These credentials do not match our records.")]);
}
