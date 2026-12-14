use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("outbox_messages", |table| {
            table.uuid("id").primary();
            table.string("event_type").length(64);
            table.uuid("aggregate_id").index();
            table.jsonb("payload");
            table.string("correlation_id").nullable().index();
            table.integer("attempts").default(0);
            table.text("last_error").nullable();
            table.timestamp("published_at").nullable().index();
            table.timestamps();
        })
        .await
}
