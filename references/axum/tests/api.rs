//! The identity `/api` over HTTP, mirroring the Laravel for Rust reference's feature
//! tests: registration, listing with search and pagination, showing, updating and
//! removing users, with the same statuses, codes and `422` fields.

mod support;

use axum::http::{Method, StatusCode};
use serde_json::json;
use support::{password_hash, seed_user, seed_user_with_hash};

#[tokio::test]
async fn the_api_requires_a_token() {
    let test = crate::test_db_or_skip!();
    let app = test.app();

    app.get("/api/users")
        .await
        .assert_unauthorized()
        .assert_json_path("message", "Unauthenticated.");
    app.get_as("/api/users", "invalid-token").await.assert_unauthorized();

    test.cleanup().await;
}

#[tokio::test]
async fn a_user_can_be_registered_through_the_api() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    let response = app
        .post(
            "/api/users",
            Some(&admin.token),
            json!({
                "name": "John Smith",
                "email": "John@Example.com",
                "password": "a-secure-password-123",
                "password_confirmation": "a-secure-password-123",
            }),
        )
        .await;
    response
        .assert_created()
        .assert_json_path("email", "john@example.com")
        .assert_json_path("role", "member")
        .assert_json_path("version", 1);
    assert!(response.json().get("api_token").is_none(), "{}", response.text);

    test.cleanup().await;
}

#[tokio::test]
async fn the_api_rejects_a_taken_email_and_invalid_input() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    app.post(
        "/api/users",
        Some(&admin.token),
        json!({
            "name": "Outro Admin",
            "email": "admin@example.test",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }),
    )
    .await
    .assert_invalid(&["email"]);

    let response = app
        .post(
            "/api/users",
            Some(&admin.token),
            json!({ "name": "", "email": "invalid", "password": "short", "role": "owner" }),
        )
        .await;
    response.assert_invalid(&["name", "email", "password", "role"]);
    let errors = response.json()["errors"].clone();
    assert_eq!(errors["name"][0], "The name field is required.");
    assert_eq!(errors["email"][0], "The email field must be a valid email address.");
    assert_eq!(errors["role"][0], "The selected role is invalid.");
    assert!(
        errors["password"]
            .as_array()
            .is_some_and(|messages| messages.len() == 2),
        "too short and unconfirmed: {}",
        response.text
    );

    // A body that is not a JSON object, and a field of the wrong type, are 422s too.
    let response = app
        .request(
            Method::POST,
            "/api/users",
            Some(&admin.token),
            Some(json!({ "name": 42, "email": "jane@example.com", "password": "a-secure-password-123", "password_confirmation": "a-secure-password-123" })),
            &[],
        )
        .await;
    response.assert_invalid(&["name"]);

    test.cleanup().await;
}

#[tokio::test]
async fn the_user_list_is_paginated_and_searchable() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let hash = password_hash().await;
    for index in 0..11 {
        seed_user_with_hash(
            &test.db,
            &format!("Ana {index:02}"),
            &format!("ana{index}@example.com"),
            "member",
            &hash,
        )
        .await;
    }

    let response = app.get_as("/api/users", &admin.token).await;
    response
        .assert_ok()
        .assert_json_path("total", 12)
        .assert_json_path("per_page", 10);
    assert_eq!(response.json()["data"].as_array().unwrap().len(), 10);
    assert_eq!(response.json()["last_page"], 2);
    assert_eq!(response.json()["from"], 1);
    assert_eq!(response.json()["to"], 10);

    let response = app.get_as("/api/users?page=2", &admin.token).await;
    assert_eq!(response.json()["data"].as_array().unwrap().len(), 2);

    let response = app.get_as("/api/users?search=ana1", &admin.token).await;
    response.assert_json_path("total", 2);
    assert!(
        response.json()["next_page_url"].is_null(),
        "one page of matches: {}",
        response.text
    );

    let response = app.get_as("/api/users?search=ANA", &admin.token).await;
    response.assert_json_path("total", 11);
    let next = response.json()["next_page_url"].as_str().unwrap().to_owned();
    assert!(next.contains("search=ANA"), "links keep the search term: {next}");

    let response = app.get_as("/api/users?search=example.test", &admin.token).await;
    response
        .assert_json_path("total", 1)
        .assert_json_path("data.0.name", "Admin");

    test.cleanup().await;
}

#[tokio::test]
async fn members_cannot_register_or_remove_users() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let member = seed_user(&test.db, "Member", "member@example.test", "member").await;
    let other = seed_user(&test.db, "Other", "other@example.test", "member").await;

    app.post(
        "/api/users",
        Some(&member.token),
        json!({
            "name": "Jane Doe",
            "email": "jane@example.com",
            "password": "a-secure-password-123",
            "password_confirmation": "a-secure-password-123",
        }),
    )
    .await
    .assert_forbidden()
    .assert_json_path("code", "forbidden");

    app.delete(&format!("/api/users/{}", other.id), Some(&member.token))
        .await
        .assert_forbidden();
    app.get_as("/api/users", &member.token).await.assert_ok();

    test.cleanup().await;
}

fn changes(name: &str, email: &str, role: &str, expected_version: Option<u64>) -> serde_json::Value {
    json!({ "name": name, "email": email, "role": role, "expected_version": expected_version })
}

#[tokio::test]
async fn a_user_can_be_shown_and_updated_through_the_api() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.com", "member").await;

    app.get_as(&format!("/api/users/{}", jane.id), &admin.token)
        .await
        .assert_ok()
        .assert_json_path("email", "jane@example.com")
        .assert_json_path("version", 1);

    app.put(
        &format!("/api/users/{}", jane.id),
        Some(&admin.token),
        changes("Jane Smith", "Jane.Smith@Example.com", "admin", Some(1)),
    )
    .await
    .assert_ok()
    .assert_json_path("name", "Jane Smith")
    .assert_json_path("email", "jane.smith@example.com")
    .assert_json_path("role", "admin")
    .assert_json_path("version", 2);

    app.get_as(&format!("/api/users/{}", uuid::Uuid::now_v7()), &admin.token)
        .await
        .assert_not_found()
        .assert_json_path("code", "not_found");
    app.get_as("/api/users/not-a-uuid", &admin.token)
        .await
        .assert_not_found()
        .assert_json_path("code", "not_found");

    test.cleanup().await;
}

#[tokio::test]
async fn updates_refuse_stale_versions_taken_emails_members_and_self_demotion() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.com", "member").await;
    let member = seed_user(&test.db, "Member", "member@example.com", "member").await;

    app.put(
        &format!("/api/users/{}", jane.id),
        Some(&admin.token),
        changes("Jane", "jane@example.com", "member", Some(7)),
    )
    .await
    .assert_status(StatusCode::CONFLICT)
    .assert_json_path("code", "conflict.stale_version");
    app.put(
        &format!("/api/users/{}", jane.id),
        Some(&admin.token),
        changes("Jane", "member@example.com", "member", None),
    )
    .await
    .assert_invalid(&["email"]);
    app.put(
        &format!("/api/users/{}", jane.id),
        Some(&member.token),
        changes("Jane", "jane@example.com", "member", None),
    )
    .await
    .assert_forbidden();
    app.put(
        &format!("/api/users/{}", admin.id),
        Some(&admin.token),
        changes("Admin", "admin@example.test", "member", None),
    )
    .await
    .assert_forbidden()
    .assert_json_path("code", "identity.cannot_demote_self");
    app.put(
        &format!("/api/users/{}", jane.id),
        Some(&admin.token),
        changes("Jane Smith", "jane.smith@example.com", "owner", Some(1)),
    )
    .await
    .assert_invalid(&["role"]);

    test.cleanup().await;
}

#[tokio::test]
async fn a_removal_may_check_the_version_it_saw() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    let jane = seed_user(&test.db, "Jane Doe", "jane@example.com", "member").await;

    app.delete(
        &format!("/api/users/{}?expected_version=7", jane.id),
        Some(&admin.token),
    )
    .await
    .assert_status(StatusCode::CONFLICT);
    app.delete(
        &format!("/api/users/{}?expected_version=1", jane.id),
        Some(&admin.token),
    )
    .await
    .assert_no_content();
    app.get_as(&format!("/api/users/{}", jane.id), &admin.token)
        .await
        .assert_not_found();

    // An admin never removes themselves.
    app.delete(&format!("/api/users/{}", admin.id), Some(&admin.token))
        .await
        .assert_forbidden()
        .assert_json_path("code", "identity.cannot_remove_self");

    test.cleanup().await;
}

#[tokio::test]
async fn messages_carry_the_requests_correlation_id() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;

    let response = app
        .request(
            Method::POST,
            "/api/users",
            Some(&admin.token),
            Some(json!({
                "name": "Jane Doe",
                "email": "jane@example.com",
                "password": "a-secure-password-123",
                "password_confirmation": "a-secure-password-123",
            })),
            &[("x-request-id", "req-correlation-1")],
        )
        .await;
    response.assert_created();
    assert_eq!(response.header("x-request-id"), Some("req-correlation-1"));

    // The outbox row the registration recorded carries the same id.
    let found = test
        .db
        .execute_unprepared(
            "SELECT 1 FROM outbox_messages WHERE correlation_id = 'req-correlation-1' \
             AND event_type = 'identity.user_registered'",
        )
        .await
        .unwrap();
    assert_eq!(found, 1, "the outbox message carries the correlation id");

    test.cleanup().await;
}
