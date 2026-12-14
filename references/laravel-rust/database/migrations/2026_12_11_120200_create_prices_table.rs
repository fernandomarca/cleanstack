use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("prices", |table| {
            table.uuid("id").primary();
            table.string("sku").length(32);
            table.string("currency").length(3);
            table.big_integer("unit_price_minor");
            table.timestamps();

            table.unique(["sku", "currency"]);
        })
        .await
}
