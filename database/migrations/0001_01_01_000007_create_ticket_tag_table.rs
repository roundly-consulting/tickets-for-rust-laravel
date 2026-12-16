//! The ticket ↔ tag pivot (the PHP twin's `0007_create_ticket_tag_table`).

use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_tag", |table| {
            crate::keys::ticket_column(table, "ticket_id");
            table.foreign("ticket_id").references("tickets", "id").cascade_on_delete();
            table.foreign_id("ticket_tag_id").references("ticket_tags").cascade_on_delete();
            table.timestamp("created_at").nullable();
            table.unique(["ticket_id", "ticket_tag_id"]);
        })
        .await
}
