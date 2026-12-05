//! Links between tickets (the PHP twin's `0009_create_ticket_links_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_links", |table| {
            table.id();
            table.foreign_id("ticket_id");
            table.foreign("ticket_id").references("tickets", "id").cascade_on_delete();
            table.foreign_id("related_ticket_id");
            table.foreign("related_ticket_id").references("tickets", "id").cascade_on_delete();
            table.string("type").length(32);
            table.nullable_morphs("created_by");
            table.timestamp("created_at").nullable();
            table.unique(["ticket_id", "related_ticket_id", "type"]);
            table.index(["related_ticket_id", "type"]);
        })
        .await
}
