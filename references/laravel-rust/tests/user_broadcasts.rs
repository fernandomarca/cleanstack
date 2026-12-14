use infrastructure::identity::UserModel;
use infrastructure::identity::{UserCreated, UserRemoved, UserUpdated};
use laravel::broadcast;
use laravel::model::create;
use laravel::testing::prelude::*;

fn with_reverb() -> Application {
    app::testing::configure()
        .with_env("BROADCAST_CONNECTION", "reverb")
        .with_env("REVERB_APP_ID", "test-app")
        .with_env("REVERB_APP_KEY", "test-key")
        .with_env("REVERB_APP_SECRET", "test-secret")
        .create()
}

async fn admin() -> UserModel {
    create!(UserModel::factory().admin() { name: "Admin", email: "admin@example.test" })
        .await
        .unwrap()
}

#[laravel::test]
async fn registering_a_user_broadcasts_on_the_users_channel(app: Application) {
    let admin = admin().await;
    let broadcasts = broadcast::fake();

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_created();

    broadcasts.assert_broadcasted_where::<UserCreated>(|event| {
        event.channels == ["private-users"]
            && event.payload["created_by"] == admin.id.to_string()
            && event.payload.get("email").is_none()
            && event.payload.get("name").is_none()
    });
}

#[laravel::test]
async fn removing_a_user_broadcasts_on_the_users_channel(app: Application) {
    let admin = admin().await;
    let user = UserModel::factory().create().await.unwrap();
    let broadcasts = broadcast::fake();

    app.delete(format!("/api/users/{}", user.id))
        .acting_as(&admin)
        .await
        .assert_no_content();

    broadcasts.assert_broadcasted_where::<UserRemoved>(|event| {
        event.channels == ["private-users"] && event.payload["user_id"] == user.id.to_string()
    });
}

#[laravel::test]
async fn updating_a_user_broadcasts_on_the_users_channel(app: Application) {
    let admin = admin().await;
    let user = UserModel::factory().create().await.unwrap();
    let broadcasts = broadcast::fake();

    app.put(format!("/api/users/{}", user.id))
        .acting_as(&admin)
        .json(json!({ "name": "Renamed", "email": "renamed@example.com", "role": "member" }))
        .await
        .assert_ok();

    broadcasts.assert_broadcasted_where::<UserUpdated>(|event| {
        event.channels == ["private-users"]
            && event.payload["user_id"] == user.id.to_string()
            && event.payload["updated_by"] == admin.id.to_string()
    });
}

// cleanstack:web:start
#[laravel::test(app = with_reverb)]
async fn signed_in_users_may_subscribe_to_the_users_channel(app: Application) {
    let admin = admin().await;

    app.post("/broadcasting/auth")
        .acting_as(&admin)
        .form([("socket_id", "1234.5678"), ("channel_name", "private-users")])
        .await
        .assert_ok();
}
// cleanstack:web:end

// cleanstack:web:start
#[laravel::test(app = with_reverb)]
async fn guests_may_not_subscribe_to_the_users_channel(app: Application) {
    app.post("/broadcasting/auth")
        .form([("socket_id", "1234.5678"), ("channel_name", "private-users")])
        .await
        .assert_forbidden();
}
// cleanstack:web:end

#[laravel::test(app = with_reverb)]
async fn api_clients_subscribe_to_the_users_channel_with_their_token(app: Application) {
    create!(UserModel::factory() { email: "mobile@example.test", password: "test-password" })
        .await
        .unwrap();
    let issued = app
        .post("/api/tokens")
        .json(json!({ "email": "mobile@example.test", "password": "test-password" }))
        .await;
    let token = issued.json()["token"].as_str().unwrap().to_owned();

    app.post("/api/broadcasting/auth")
        .token(&token)
        .json(json!({ "socket_id": "1234.5678", "channel_name": "private-users" }))
        .await
        .assert_ok();
}

#[laravel::test(app = with_reverb)]
async fn api_clients_without_a_token_may_not_subscribe(app: Application) {
    app.post("/api/broadcasting/auth")
        .json(json!({ "socket_id": "1234.5678", "channel_name": "private-users" }))
        .await
        .assert_unauthorized();
}
