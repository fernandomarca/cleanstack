use infrastructure::identity::UserModel;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn admin() -> UserModel {
    create!(UserModel::factory().admin() { name: "Admin", email: "admin@example.test" })
        .await
        .unwrap()
}

#[laravel::test]
async fn guests_are_redirected_to_the_login_page(app: Application) {
    app.get("/users").await.assert_redirect_to("/login");
    app.get("/users/create").await.assert_redirect_to("/login");
    app.post("/users").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn the_api_requires_a_token(app: Application) {
    app.get("/api/users").await.assert_unauthorized();

    app.get("/api/users").token("invalid-token").await.assert_unauthorized();
}

#[laravel::test]
async fn the_registration_page_renders(app: Application) {
    let admin = admin().await;

    app.get("/users/create").acting_as(&admin).await.assert_ok();
}

#[laravel::test]
async fn a_user_can_be_registered_from_the_form(app: Application) {
    let admin = admin().await;

    app.post("/users")
        .acting_as(&admin)
        .from("/users/create")
        .form([
            ("name", "Jane Doe"),
            ("email", "Jane@Example.com"),
            ("password", "a-secure-password-123"),
            ("password_confirmation", "a-secure-password-123"),
        ])
        .await
        .assert_redirect_to("/users");

    app.assert_database_has("users", json!({ "name": "Jane Doe", "email": "jane@example.com" }))
        .await;
}

#[laravel::test]
async fn the_form_rejects_invalid_input(app: Application) {
    let admin = admin().await;

    app.post("/users")
        .acting_as(&admin)
        .from("/users/create")
        .form([("name", ""), ("email", "invalid"), ("password", "x")])
        .await
        .assert_redirect_back_with_errors(&["name", "email", "password"]);
}

#[laravel::test]
async fn a_user_can_be_registered_through_the_api(app: Application) {
    let admin = admin().await;

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "John Smith",
            "email": "john@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_created()
        .assert_json_path("email", "john@example.com")
        .assert_json_missing_path("api_token");
}

#[laravel::test]
async fn the_api_rejects_a_taken_email(app: Application) {
    let admin = admin().await;

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "Outro Admin",
            "email": "admin@example.test",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_invalid(&["email"]);
}

#[laravel::test]
async fn the_user_list_is_paginated(app: Application) {
    let admin = admin().await;
    UserModel::factory().count(11).create().await.unwrap();

    app.get("/api/users")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("total", 12)
        .assert_json_count_at("data", 10);

    app.get("/api/users?page=2")
        .acting_as(&admin)
        .await
        .assert_json_count_at("data", 2);

    app.get("/users").acting_as(&admin).await.assert_ok();
}

#[laravel::test]
async fn users_can_be_searched_by_name_or_email(app: Application) {
    let admin = admin().await;
    create!(UserModel::factory() { name: "Jane Doe", email: "jane@example.com" })
        .await
        .unwrap();
    create!(UserModel::factory() { name: "John Smith", email: "john@example.org" })
        .await
        .unwrap();

    app.get("/api/users?search=jane")
        .acting_as(&admin)
        .await
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.name", "Jane Doe");

    app.get("/api/users?search=example.org")
        .acting_as(&admin)
        .await
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.name", "John Smith");

    app.get("/api/users?search=DOE")
        .acting_as(&admin)
        .await
        .assert_json_count_at("data", 1);
}

#[laravel::test]
async fn pagination_links_keep_the_search_term(app: Application) {
    let admin = admin().await;
    UserModel::factory()
        .count(12)
        .state(|user, fake| user.name(format!("Ana {}", fake.name())))
        .create()
        .await
        .unwrap();

    app.get("/api/users?search=ana")
        .acting_as(&admin)
        .await
        .assert_json_path("total", 12)
        .assert_json_path_where("next_page_url", |url: String| url.contains("search=ana"));
}

#[laravel::test]
async fn a_registered_user_can_log_in_with_the_chosen_password(app: Application) {
    let admin = admin().await;

    app.post("/users")
        .acting_as(&admin)
        .form([
            ("name", "Jane Doe"),
            ("email", "jane@example.com"),
            ("password", "a-secure-password-123"),
            ("password_confirmation", "a-secure-password-123"),
        ])
        .await
        .assert_redirect_to("/users");

    app.post("/login")
        .form([("email", "jane@example.com"), ("password", "a-secure-password-123")])
        .await
        .assert_redirect_to("/users")
        .assert_authenticated();
}

#[laravel::test]
async fn members_cannot_register_or_remove_users(app: Application) {
    let member = create!(UserModel::factory() { email: "member@example.test" })
        .await
        .unwrap();
    let other = UserModel::factory().create().await.unwrap();

    app.post("/api/users")
        .acting_as(&member)
        .json(json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }))
        .await
        .assert_forbidden()
        .assert_json_path("code", "forbidden");

    app.delete(format!("/api/users/{}", other.id))
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.get("/users").acting_as(&member).await.assert_ok();
}

fn changes(name: &str, email: &str, role: &str, expected_version: Option<u64>) -> serde_json::Value {
    json!({ "name": name, "email": email, "role": role, "expected_version": expected_version })
}

#[laravel::test]
async fn a_user_can_be_shown_and_updated_through_the_api(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { name: "Jane Doe", email: "jane@example.com" })
        .await
        .unwrap();

    app.get(format!("/api/users/{}", jane.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("email", "jane@example.com")
        .assert_json_path("version", 1);

    app.put(format!("/api/users/{}", jane.id))
        .acting_as(&admin)
        .json(changes("Jane Smith", "Jane.Smith@Example.com", "admin", Some(1)))
        .await
        .assert_ok()
        .assert_json_path("name", "Jane Smith")
        .assert_json_path("email", "jane.smith@example.com")
        .assert_json_path("role", "admin")
        .assert_json_path("version", 2);

    app.assert_database_has(
        "outbox_messages",
        json!({ "event_type": "identity.user_updated", "aggregate_id": jane.id }),
    )
    .await;
}

#[laravel::test]
async fn updates_refuse_stale_versions_taken_emails_members_and_self_demotion(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { email: "jane@example.com" })
        .await
        .unwrap();
    let member = create!(UserModel::factory() { email: "member@example.com" })
        .await
        .unwrap();
    let update = |actor: &UserModel, target: &UserModel, body| {
        app.put(format!("/api/users/{}", target.id)).acting_as(actor).json(body)
    };

    update(&admin, &jane, changes("Jane", "jane@example.com", "member", Some(7)))
        .await
        .assert_status(409)
        .assert_json_path("code", "conflict.stale_version");
    update(&admin, &jane, changes("Jane", "member@example.com", "member", None))
        .await
        .assert_invalid(&["email"]);
    update(&member, &jane, changes("Jane", "jane@example.com", "member", None))
        .await
        .assert_forbidden();
    update(&admin, &admin, changes("Admin", "admin@example.test", "member", None))
        .await
        .assert_forbidden()
        .assert_json_path("code", "identity.cannot_demote_self");
}

#[laravel::test]
async fn a_removal_may_check_the_version_it_saw(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { email: "jane@example.com" })
        .await
        .unwrap();

    app.delete(format!("/api/users/{}?expected_version=7", jane.id))
        .acting_as(&admin)
        .await
        .assert_status(409);
    app.delete(format!("/api/users/{}?expected_version=1", jane.id))
        .acting_as(&admin)
        .await
        .assert_no_content();
}

#[laravel::test]
async fn an_admin_edits_a_user_from_the_form(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { name: "Jane Doe", email: "jane@example.com" })
        .await
        .unwrap();

    app.get(format!("/users/{}/edit", jane.id))
        .acting_as(&admin)
        .await
        .assert_ok();

    app.put(format!("/users/{}", jane.id))
        .acting_as(&admin)
        .from(&format!("/users/{}/edit", jane.id))
        .form([
            ("name", "Jane Smith"),
            ("email", "jane.smith@example.com"),
            ("role", "admin"),
            ("expected_version", "1"),
        ])
        .await
        .assert_redirect_to("/users");

    app.assert_database_has(
        "users",
        json!({ "id": jane.id, "name": "Jane Smith", "role": "admin", "version": 2 }),
    )
    .await;
}

#[laravel::test]
async fn the_edit_form_refuses_a_stale_version_and_members(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { email: "jane@example.com" })
        .await
        .unwrap();
    let member = create!(UserModel::factory() { email: "member@example.com" })
        .await
        .unwrap();
    let form = |version: &'static str| {
        [
            ("name", "Jane"),
            ("email", "jane@example.com"),
            ("role", "member"),
            ("expected_version", version),
        ]
    };

    app.put(format!("/users/{}", jane.id))
        .acting_as(&admin)
        .form(form("7"))
        .await
        .assert_status(409);
    app.put(format!("/users/{}", jane.id))
        .acting_as(&member)
        .form(form("1"))
        .await
        .assert_forbidden();
}

#[laravel::test]
async fn the_api_refuses_a_role_other_than_admin_or_member(app: Application) {
    let admin = admin().await;
    let jane = create!(UserModel::factory() { name: "Jane Doe", email: "jane@example.com" })
        .await
        .unwrap();

    app.post("/api/users")
        .acting_as(&admin)
        .json(json!({
            "name": "John Smith",
            "email": "john@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
            "role": "owner",
        }))
        .await
        .assert_invalid(&["role"]);
    app.assert_database_missing("users", json!({ "email": "john@example.com" }))
        .await;

    app.put(format!("/api/users/{}", jane.id))
        .acting_as(&admin)
        .json(changes("Jane Smith", "jane.smith@example.com", "owner", Some(1)))
        .await
        .assert_invalid(&["role"]);
    app.assert_database_has(
        "users",
        json!({ "id": jane.id, "name": "Jane Doe", "email": "jane@example.com", "role": "member", "version": 1 }),
    )
    .await;
}
