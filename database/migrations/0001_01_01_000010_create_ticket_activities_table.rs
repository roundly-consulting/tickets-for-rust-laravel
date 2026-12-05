//! The append-only activity timeline (the PHP twin's `0010_create_ticket_activities_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_activities", |table| {
            table.id();
            table.foreign_id("ticket_id");
            table.foreign("ticket_id").references("tickets", "id").cascade_on_delete();
            table.string("type").length(48);
            table.nullable_morphs("actor");
            table.boolean("is_system").default("0");
            table.string("visibility").length(16);
            table.jsonb("properties").nullable();
            table.timestamp("occurred_at");
            table.index(["ticket_id", "occurred_at"]);
        })
        .await
}
