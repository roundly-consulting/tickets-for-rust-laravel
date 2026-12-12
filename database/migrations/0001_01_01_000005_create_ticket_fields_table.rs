//! Custom field definitions (the PHP twin's `0005_create_ticket_fields_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_fields", |table| {
            table.id();
            crate::keys::host_morphs(table, "project", true);
            table.foreign_id("category_id").nullable().references("ticket_categories").cascade_on_delete();
            table.string("key").length(64).index();
            table.json("label");
            table.json("help").nullable();
            table.string("type").length(32);
            table.jsonb("options").nullable();
            table.jsonb("rules").nullable();
            table.boolean("required").default("0");
            table.boolean("encrypted").default("0");
            table.jsonb("default").nullable();
            table.boolean("requester_visible").default("1");
            table.boolean("requester_editable").default("0");
            table.integer("position").unsigned().default("0");
            table.boolean("is_active").default("1");
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
