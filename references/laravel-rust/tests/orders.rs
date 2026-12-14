use infrastructure::identity::UserModel;
use infrastructure::sales::{OrderCancelled, OrderPlaced, PriceModel};
use laravel::broadcast;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// The prices the tests order at: both SKUs cost 12.50 in BRL.
async fn price_list() {
    for sku in ["AB-1", "CD-2"] {
        create!(PriceModel {
            sku,
            currency: "BRL",
            unit_price_minor: 1250_i64,
        })
        .await
        .unwrap();
    }
}

async fn customer(email: &str) -> UserModel {
    create!(UserModel::factory() { email }).await.unwrap()
}

fn id_of(response: &TestResponse) -> String {
    response.json()["id"].as_str().unwrap().to_owned()
}

async fn draft(app: &Application, user: &UserModel) -> String {
    let response = app
        .post("/api/orders")
        .acting_as(user)
        .json(json!({ "currency": "brl" }))
        .await;
    response.assert_created();

    id_of(&response)
}

async fn add_line(
    app: &Application,
    user: &UserModel,
    order: &str,
    sku: &str,
    expected_version: Option<u64>,
) -> TestResponse {
    app.post(format!("/api/orders/{order}/lines"))
        .acting_as(user)
        .json(json!({ "sku": sku, "quantity": 2, "expected_version": expected_version }))
        .await
}

#[laravel::test]
async fn a_customer_drafts_fills_places_and_cancels_an_order(app: Application) {
    price_list().await;
    let jane = customer("jane@example.com").await;

    let created = app
        .post("/api/orders")
        .acting_as(&jane)
        .json(json!({ "currency": "brl" }))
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

    app.post(format!("/api/orders/{order}/placement"))
        .acting_as(&jane)
        .json(json!({ "expected_version": 2 }))
        .await
        .assert_ok()
        .assert_json_path("status", "placed")
        .assert_json_path("version", 3);

    app.post(format!("/api/orders/{order}/cancellation"))
        .acting_as(&jane)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json_path("status", "cancelled");

    app.get(format!("/api/orders/{order}"))
        .acting_as(&jane)
        .await
        .assert_ok()
        .assert_json_path("version", 4);
}

#[laravel::test]
async fn a_stale_version_gets_a_conflict_with_a_stable_code(app: Application) {
    price_list().await;
    let jane = customer("jane@example.com").await;
    let order = draft(&app, &jane).await;
    add_line(&app, &jane, &order, "AB-1", Some(1)).await.assert_ok();

    add_line(&app, &jane, &order, "CD-2", Some(1))
        .await
        .assert_status(409)
        .assert_json_path("code", "conflict.stale_version");
}

#[laravel::test]
async fn domain_rules_come_back_with_their_codes(app: Application) {
    price_list().await;
    let jane = customer("jane@example.com").await;
    let order = draft(&app, &jane).await;

    app.post(format!("/api/orders/{order}/placement"))
        .acting_as(&jane)
        .json(json!({}))
        .await
        .assert_status(409)
        .assert_json_path("code", "sales.order_empty");

    add_line(&app, &jane, &order, "not a sku!", None)
        .await
        .assert_invalid(&["sku"]);
    add_line(&app, &jane, &order, "ZZ-9", None)
        .await
        .assert_invalid(&["sku"]);

    app.post("/api/orders")
        .acting_as(&jane)
        .json(json!({ "currency": "XYZ" }))
        .await
        .assert_invalid(&["currency"]);
}

#[laravel::test]
async fn other_customers_orders_look_missing(app: Application) {
    price_list().await;
    let jane = customer("jane@example.com").await;
    let john = customer("john@example.org").await;
    let order = draft(&app, &jane).await;

    app.get(format!("/api/orders/{order}"))
        .acting_as(&john)
        .await
        .assert_not_found()
        .assert_json_path("code", "not_found");
    add_line(&app, &john, &order, "AB-1", None).await.assert_not_found();
}

#[laravel::test]
async fn customers_list_their_own_orders_and_admins_list_all(app: Application) {
    let jane = customer("jane@example.com").await;
    let john = customer("john@example.org").await;
    let admin = create!(UserModel::factory().admin() { email: "admin@example.test" })
        .await
        .unwrap();
    draft(&app, &jane).await;
    draft(&app, &jane).await;
    draft(&app, &john).await;

    app.get("/api/orders")
        .acting_as(&jane)
        .await
        .assert_json_path("total", 2);
    app.get("/api/orders")
        .acting_as(&admin)
        .await
        .assert_json_path("total", 3);
}

#[laravel::test]
async fn placing_and_cancelling_broadcast_to_the_customers_channel(app: Application) {
    price_list().await;
    let jane = customer("jane@example.com").await;
    let order = draft(&app, &jane).await;
    add_line(&app, &jane, &order, "AB-1", None).await.assert_ok();
    let broadcasts = broadcast::fake();

    app.post(format!("/api/orders/{order}/placement"))
        .acting_as(&jane)
        .json(json!({}))
        .await
        .assert_ok();
    app.post(format!("/api/orders/{order}/cancellation"))
        .acting_as(&jane)
        .json(json!({}))
        .await
        .assert_ok();

    let channel = format!("private-orders.{}", jane.id);
    broadcasts.assert_broadcasted_where::<OrderPlaced>(|event| {
        event.channels == [channel.clone()]
            && event.payload["total_minor"] == 2500
            && event.payload["currency"] == "BRL"
    });
    broadcasts.assert_broadcasted_where::<OrderCancelled>(|event| event.channels == [channel.clone()]);
}

#[laravel::test]
async fn the_order_api_requires_a_token(app: Application) {
    app.get("/api/orders").await.assert_unauthorized();
    app.post("/api/orders")
        .json(json!({ "currency": "BRL" }))
        .await
        .assert_unauthorized();
}

fn with_reverb() -> Application {
    app::testing::configure()
        .with_env("BROADCAST_CONNECTION", "reverb")
        .with_env("REVERB_APP_ID", "test-app")
        .with_env("REVERB_APP_KEY", "test-key")
        .with_env("REVERB_APP_SECRET", "test-secret")
        .create()
}

#[laravel::test(app = with_reverb)]
async fn customers_may_follow_only_their_own_orders_channel(app: Application) {
    let jane = customer("jane@example.com").await;
    let john = customer("john@example.org").await;
    let channel = format!("private-orders.{}", jane.id);

    app.post("/broadcasting/auth")
        .acting_as(&jane)
        .form([("socket_id", "1234.5678"), ("channel_name", channel.as_str())])
        .await
        .assert_ok();

    app.post("/broadcasting/auth")
        .acting_as(&john)
        .form([("socket_id", "1234.5678"), ("channel_name", channel.as_str())])
        .await
        .assert_forbidden();
}
