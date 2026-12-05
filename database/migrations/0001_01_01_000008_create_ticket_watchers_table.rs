//! Watchers (the PHP twin's `0008_create_ticket_watchers_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_watchers", |table| {
            table.id();
            table.foreign_id("ticket_id");
            table.foreign("ticket_id").references("tickets", "id").cascade_on_delete();
            table.morphs("watcher");
            table.boolean("auto").default("0");
            table.timestamp("created_at").nullable();
            table.unique(["ticket_id", "watcher_type", "watcher_id"]);
        })
        .await
}
