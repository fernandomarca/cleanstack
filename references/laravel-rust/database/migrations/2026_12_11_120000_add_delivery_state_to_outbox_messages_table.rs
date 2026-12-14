use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("outbox_messages", |table| {
            table.integer("event_version").default(1);
            table.timestamp("failed_at").nullable().index();
        })
        .await
}
