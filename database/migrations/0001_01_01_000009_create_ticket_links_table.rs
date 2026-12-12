//! Links between tickets (the PHP twin's `0009_create_ticket_links_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_links", |table| {
            table.id();
            crate::keys::ticket_column(table, "ticket_id");
            table.foreign("ticket_id").references("tickets", "id").cascade_on_delete();
            crate::keys::ticket_column(table, "related_ticket_id");
            table.foreign("related_ticket_id").references("tickets", "id").cascade_on_delete();
            table.string("type").length(32);
            crate::keys::host_morphs(table, "created_by", true);
            table.timestamp("created_at").nullable();
            table.unique(["ticket_id", "related_ticket_id", "type"]);
            table.index(["related_ticket_id", "type"]);
        })
        .await
}
