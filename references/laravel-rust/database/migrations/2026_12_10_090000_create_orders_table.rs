use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("orders", |table| {
            table.uuid("id").primary();
            table.uuid("customer_id").index();
            table.string("currency").length(3);
            table.string("status").length(16);
            table.big_integer("version");
            table.timestamp("placed_at").nullable();
            table.timestamp("cancelled_at").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("order_lines", |table| {
            table.uuid("id").primary();
            table.foreign_uuid("order_id").constrained().cascade_on_delete();
            table.integer("position");
            table.string("sku").length(32);
            table.integer("quantity");
            table.big_integer("unit_price_minor");
            table.timestamps();
        })
        .await
}
