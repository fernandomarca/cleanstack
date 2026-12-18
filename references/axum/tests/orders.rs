//! The sales `/api` over HTTP, mirroring the Laravel for Rust reference's feature
//! tests: drafting, filling, placing and cancelling an order, stale-version conflicts,
//! domain rules with their codes, and other customers' orders looking missing.

mod support;

use axum::http::StatusCode;
use serde_json::json;
use support::{SeededUser, TestApp, TestResponse, seed_user};

/// The prices the tests order at: both SKUs cost 12.50 in BRL.
async fn price_list(db: &infrastructure::shared::Database) {
    for sku in ["AB-1", "CD-2"] {
        db.execute_unprepared(&format!(
            "INSERT INTO prices (id, sku, currency, unit_price_minor, created_at, updated_at) \
             VALUES ('{}', '{sku}', 'BRL', 1250, now(), now())",
            uuid::Uuid::now_v7()
        ))
        .await
        .unwrap();
    }
}

async fn customer(db: &infrastructure::shared::Database, email: &str) -> SeededUser {
    seed_user(db, "Customer", email, "member").await
}

fn id_of(response: &TestResponse) -> String {
    response.json()["id"].as_str().unwrap().to_owned()
}

async fn draft(app: &TestApp, user: &SeededUser) -> String {
    let response = app
        .post("/api/orders", Some(&user.token), json!({ "currency": "brl" }))
        .await;
    response.assert_created();
    id_of(&response)
}

async fn add_line(
    app: &TestApp,
    user: &SeededUser,
    order: &str,
    sku: &str,
    expected_version: Option<u64>,
) -> TestResponse {
    app.post(
        &format!("/api/orders/{order}/lines"),
        Some(&user.token),
        json!({ "sku": sku, "quantity": 2, "expected_version": expected_version }),
    )
    .await
}

#[tokio::test]
async fn a_customer_drafts_fills_places_and_cancels_an_order() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    price_list(&test.db).await;
    let jane = customer(&test.db, "jane@example.com").await;

    let created = app
        .post("/api/orders", Some(&jane.token), json!({ "currency": "brl" }))
        .await;
    created
        .assert_created()
        .assert_json_path("status", "draft")
        .assert_json_path("currency", "BRL")
        .assert_json_path("version", 1)
        .assert_json_path("customer_id", jane.id.to_string());
    let order = id_of(&created);

    add_line(&app, &jane, &order, "ab-1", Some(1))
        .await
        .assert_ok()
        .assert_json_path("lines.0.sku", "AB-1")
        .assert_json_path("total_minor", 2500)
        .assert_json_path("version", 2);

    app.post(
        &format!("/api/orders/{order}/placement"),
        Some(&jane.token),
        json!({ "expected_version": 2 }),
    )
    .await
    .assert_ok()
    .assert_json_path("status", "placed")
    .assert_json_path("version", 3);

    app.post(
        &format!("/api/orders/{order}/cancellation"),
        Some(&jane.token),
        json!({}),
    )
    .await
    .assert_ok()
    .assert_json_path("status", "cancelled");

    app.get_as(&format!("/api/orders/{order}"), &jane.token)
        .await
        .assert_ok()
        .assert_json_path("version", 4);

    test.cleanup().await;
}

#[tokio::test]
async fn a_stale_version_gets_a_conflict_with_a_stable_code() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    price_list(&test.db).await;
    let jane = customer(&test.db, "jane@example.com").await;
    let order = draft(&app, &jane).await;
    add_line(&app, &jane, &order, "AB-1", Some(1)).await.assert_ok();

    add_line(&app, &jane, &order, "CD-2", Some(1))
        .await
        .assert_status(StatusCode::CONFLICT)
        .assert_json_path("code", "conflict.stale_version");

    test.cleanup().await;
}

#[tokio::test]
async fn domain_rules_come_back_with_their_codes() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    price_list(&test.db).await;
    let jane = customer(&test.db, "jane@example.com").await;
    let order = draft(&app, &jane).await;

    app.post(&format!("/api/orders/{order}/placement"), Some(&jane.token), json!({}))
        .await
        .assert_status(StatusCode::CONFLICT)
        .assert_json_path("code", "sales.order_empty");

    add_line(&app, &jane, &order, "not a sku!", None)
        .await
        .assert_invalid(&["sku"]);
    add_line(&app, &jane, &order, "ZZ-9", None)
        .await
        .assert_invalid(&["sku"]);

    app.post(
        &format!("/api/orders/{order}/lines"),
        Some(&jane.token),
        json!({ "sku": "AB-1", "quantity": 0 }),
    )
    .await
    .assert_invalid(&["quantity"]);
    app.post(
        &format!("/api/orders/{order}/lines"),
        Some(&jane.token),
        json!({ "sku": "AB-1", "quantity": 1000 }),
    )
    .await
    .assert_invalid(&["quantity"]);

    app.post("/api/orders", Some(&jane.token), json!({ "currency": "XYZ" }))
        .await
        .assert_invalid(&["currency"]);

    // A quantity of the wrong type is a 422 for that field, not a 400.
    app.post(
        &format!("/api/orders/{order}/lines"),
        Some(&jane.token),
        json!({ "sku": "AB-1", "quantity": "2" }),
    )
    .await
    .assert_invalid(&["quantity"]);

    test.cleanup().await;
}

#[tokio::test]
async fn other_customers_orders_look_missing() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    price_list(&test.db).await;
    let jane = customer(&test.db, "jane@example.com").await;
    let john = customer(&test.db, "john@example.org").await;
    let order = draft(&app, &jane).await;

    app.get_as(&format!("/api/orders/{order}"), &john.token)
        .await
        .assert_not_found()
        .assert_json_path("code", "not_found");
    add_line(&app, &john, &order, "AB-1", None).await.assert_not_found();

    test.cleanup().await;
}

#[tokio::test]
async fn customers_list_their_own_orders_and_admins_list_all() {
    let test = crate::test_db_or_skip!();
    let app = test.app();
    let jane = customer(&test.db, "jane@example.com").await;
    let john = customer(&test.db, "john@example.org").await;
    let admin = seed_user(&test.db, "Admin", "admin@example.test", "admin").await;
    draft(&app, &jane).await;
    draft(&app, &jane).await;
    draft(&app, &john).await;

    app.get_as("/api/orders", &jane.token)
        .await
        .assert_json_path("total", 2);
    let response = app.get_as("/api/orders", &admin.token).await;
    response.assert_json_path("total", 3).assert_json_path("per_page", 15);

    test.cleanup().await;
}

#[tokio::test]
async fn the_order_api_requires_a_token() {
    let test = crate::test_db_or_skip!();
    let app = test.app();

    app.get("/api/orders").await.assert_unauthorized();
    app.post("/api/orders", None, json!({ "currency": "BRL" }))
        .await
        .assert_unauthorized();

    test.cleanup().await;
}
