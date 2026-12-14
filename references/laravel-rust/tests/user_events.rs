use infrastructure::identity::UserModel;
use infrastructure::identity::{UserCreated, UserRemoved};
use infrastructure::identity::{log_user_created, log_user_removed};
use laravel::event;
use laravel::model::create;
use laravel::testing::prelude::*;
use uuid::Uuid;

async fn admin() -> UserModel {
    create!(UserModel::factory().admin() { name: "Admin", email: "admin@example.test" })
        .await
        .unwrap()
}

fn new_user(email: &str) -> [(&str, &str); 4] {
    [
        ("name", "Jane Doe"),
        ("email", email),
        ("password", "a-secure-password-123"),
        ("password_confirmation", "a-secure-password-123"),
    ]
}

// cleanstack:web:start
#[laravel::test]
async fn registering_from_the_page_records_who_created_the_user(app: Application) {
    let admin = admin().await;
    let events = event::fake().only::<UserCreated>();

    app.post("/users")
        .acting_as(&admin)
        .form(new_user("jane@example.com"))
        .await
        .assert_redirect_to("/users");

    let user = UserModel::first_where(UserModel::email.eq("jane@example.com"))
        .await
        .unwrap()
        .unwrap();
    events.assert_dispatched_where::<UserCreated>(|event| event.user_id == user.id && event.created_by == admin.id);
}
// cleanstack:web:end

#[laravel::test]
async fn registering_through_the_api_records_who_created_the_user(app: Application) {
    let admin = admin().await;
    let events = event::fake().only::<UserCreated>();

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

    events.assert_dispatched_where::<UserCreated>(|event| event.created_by == admin.id);
    events.assert_dispatched_times::<UserCreated>(1);
}

#[laravel::test]
async fn invalid_input_does_not_dispatch_created(app: Application) {
    let admin = admin().await;
    let events = event::fake().only::<UserCreated>();

    app.post("/api/users")
        .acting_as(&admin)
        .form(new_user("invalid"))
        .await
        .assert_unprocessable();

    events.assert_not_dispatched::<UserCreated>();
}

// cleanstack:web:start
#[laravel::test]
async fn removing_from_the_page_records_who_removed_the_user(app: Application) {
    let admin = admin().await;
    let user = UserModel::factory().create().await.unwrap();
    let events = event::fake().only::<UserRemoved>();

    app.delete(format!("/users/{}", user.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to("/users");

    events.assert_dispatched_where::<UserRemoved>(|event| event.user_id == user.id && event.removed_by == admin.id);
    app.assert_database_missing("users", json!({ "id": user.id })).await;
}
// cleanstack:web:end

#[laravel::test]
async fn removing_through_the_api_records_who_removed_the_user(app: Application) {
    let admin = admin().await;
    let user = UserModel::factory().create().await.unwrap();
    let events = event::fake().only::<UserRemoved>();

    app.delete(format!("/api/users/{}", user.id))
        .acting_as(&admin)
        .await
        .assert_no_content();

    events.assert_dispatched_where::<UserRemoved>(|event| event.user_id == user.id && event.removed_by == admin.id);
}

#[laravel::test]
async fn users_cannot_remove_themselves(app: Application) {
    let admin = admin().await;
    let events = event::fake().only::<UserRemoved>();

    app.delete(format!("/api/users/{}", admin.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();

    // cleanstack:web:start
    app.delete(format!("/users/{}", admin.id))
        .acting_as(&admin)
        .await
        .assert_forbidden();
    // cleanstack:web:end

    events.assert_not_dispatched::<UserRemoved>();
    app.assert_database_has("users", json!({ "id": admin.id })).await;
}

#[laravel::test]
async fn removing_a_missing_user_returns_not_found(app: Application) {
    let admin = admin().await;

    app.delete("/api/users/999999")
        .acting_as(&admin)
        .await
        .assert_not_found();
}

#[laravel::test]
async fn the_audit_listeners_handle_their_events(app: Application) -> laravel::Result<()> {
    app.listener(
        log_user_created,
        UserCreated {
            user_id: Uuid::from_u128(2),
            created_by: Uuid::from_u128(1),
        },
    )
    .await?;
    app.listener(
        log_user_removed,
        UserRemoved {
            user_id: Uuid::from_u128(2),
            removed_by: Uuid::from_u128(1),
        },
    )
    .await?;

    Ok(())
}
