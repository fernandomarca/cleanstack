use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("inbox_messages", |table| {
            table.string("consumer").length(64);
            table.uuid("message_id");
            table.timestamp("processed_at").index();

            table.primary(["consumer", "message_id"]);
        })
        .await
}
