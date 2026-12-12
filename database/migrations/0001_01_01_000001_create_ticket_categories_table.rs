//! The category tree (the PHP twin's `0001_create_ticket_categories_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_categories", |table| {
            table.id();
            table.foreign_id("parent_id").nullable().references("ticket_categories").null_on_delete();
            crate::keys::host_morphs(table, "project", true);
            table.json("name");
            table.json("description").nullable();
            table.string("slug").length(191);
            table.string("default_priority").length(32).nullable();
            table.string("default_assignee_type").nullable();
            crate::keys::host_column(table, "default_assignee_id").nullable();
            table.string("default_due_in").length(32).nullable();
            table.integer("position").unsigned().default("0");
            table.boolean("is_active").default("1");
            table.timestamps();
            table.soft_deletes();
            table
                .index(["default_assignee_type", "default_assignee_id"])
                .name("ticket_categories_default_assignee_index");
            table
                .index(["project_type", "project_id", "parent_id", "position"])
                .name("ticket_categories_tree_index");
            table
                .unique(["project_type", "project_id", "parent_id", "slug"])
                .name("ticket_categories_slug_slug_unique");
        })
        .await
}
