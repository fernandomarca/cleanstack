//! Integration between contexts: sales reacts to identity's `user_removed` event, through the
//! outbox, an anticorruption layer and an idempotent consumer.

use infrastructure::identity::UserModel;
use infrastructure::sales::{CancelDraftsOfDepartedCustomer, PriceModel};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use uuid::Uuid;

fn id_of(response: &TestResponse) -> String {
    response.json()["id"].as_str().unwrap().to_owned()
}

async fn draft(app: &Application, customer: &UserModel) -> String {
    let response = app
        .post("/api/orders")
        .acting_as(customer)
        .json(json!({ "currency": "brl" }))
        .await;
    response.assert_created();

    id_of(&response)
}

async fn placed(app: &Application, customer: &UserModel) -> String {
    let order = draft(app, customer).await;

    app.post(format!("/api/orders/{order}/lines"))
        .acting_as(customer)
        .json(json!({ "sku": "AB-1", "quantity": 1 }))
        .await
        .assert_ok();
    app.post(format!("/api/orders/{order}/placement"))
        .acting_as(customer)
        .json(json!({}))
        .await
        .assert_ok();

    order
}

#[laravel::test]
async fn removing_a_customer_cancels_their_drafts_and_keeps_their_placed_orders(app: Application) {
    let admin = create!(UserModel::factory().admin() { email: "admin@example.test" })
        .await
        .unwrap();
    let jane = create!(UserModel::factory() { email: "jane@example.com" })
        .await
        .unwrap();
    let john = create!(UserModel::factory() { email: "john@example.org" })
        .await
        .unwrap();
    create!(PriceModel {
        sku: "AB-1",
        currency: "BRL",
        unit_price_minor: 1250_i64,
    })
    .await
    .unwrap();
    let janes_draft = draft(&app, &jane).await;
    let janes_placed = placed(&app, &jane).await;
    let johns_draft = draft(&app, &john).await;

    app.delete(format!("/api/users/{}", jane.id))
        .acting_as(&admin)
        .await
        .assert_no_content();

    app.assert_database_has("orders", json!({ "id": janes_draft, "status": "cancelled" }))
        .await;
    app.assert_database_has("orders", json!({ "id": janes_placed, "status": "placed" }))
        .await;
    app.assert_database_has("orders", json!({ "id": johns_draft, "status": "draft" }))
        .await;
    app.assert_database_has(
        "outbox_messages",
        json!({ "event_type": "sales.order_cancelled", "aggregate_id": janes_draft }),
    )
    .await;
    app.assert_database_has(
        "inbox_messages",
        json!({ "consumer": "sales.cancel_drafts_of_departed_customer" }),
    )
    .await;
}

#[laravel::test]
async fn the_reaction_runs_once_per_message(app: Application) {
    let jane = create!(UserModel::factory() { email: "jane@example.com" })
        .await
        .unwrap();
    let message_id = Uuid::from_u128(42);
    let reaction = || CancelDraftsOfDepartedCustomer {
        message_id,
        customer_id: jane.id,
    };

    let first = draft(&app, &jane).await;
    app.job(reaction()).await.assert_succeeded();
    let second = draft(&app, &jane).await;
    app.job(reaction()).await.assert_succeeded();

    app.assert_database_has("orders", json!({ "id": first, "status": "cancelled" }))
        .await;
    app.assert_database_has("orders", json!({ "id": second, "status": "draft" }))
        .await;
    app.assert_database_count("inbox_messages", 1).await;
}
