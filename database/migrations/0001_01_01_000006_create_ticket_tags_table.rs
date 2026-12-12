//! Tags (the PHP twin's `0006_create_ticket_tags_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_tags", |table| {
            table.id();
            crate::keys::host_morphs(table, "project", true);
            table.string("name").length(64);
            table.string("slug").length(80);
            table.string("color").length(7).nullable();
            table.timestamps();
            table.soft_deletes();
            table
                .unique(["project_type", "project_id", "slug"])
                .name("ticket_tags_slug_slug_unique");
        })
        .await
}
