//! The tickets (the PHP twin's `0004_create_tickets_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tickets", |table| {
            crate::keys::ticket_primary_key(table);
            table.string("reference").length(32).unique();
            table.big_integer("number").unsigned();
            table.string("sequence_scope").length(191);
            table.string("subject").length(255);
            table.long_text("description").nullable();
            table.string("status").length(64).nullable().index();
            table.string("priority").length(32).index();
            table.foreign_id("category_id").nullable().references("ticket_categories").null_on_delete();
            crate::keys::host_morphs(table, "requester", false);
            crate::keys::host_morphs(table, "assignee", true);
            table.timestamp("assigned_at").nullable();
            crate::keys::host_morphs(table, "project", true);
            table.string("channel").length(32);
            table.timestamp("due_at").nullable().index();
            table.timestamp("due_soon_notified_at").nullable();
            table.timestamp("overdue_notified_at").nullable();
            table.timestamp("first_responded_at").nullable();
            table.timestamp("resolved_at").nullable();
            table.timestamp("closed_at").nullable();
            table.timestamp("last_activity_at").nullable().index();
            crate::keys::ticket_column(table, "merged_into_id").nullable().index();
            table.foreign("merged_into_id").references("tickets", "id").null_on_delete();
            table.integer("guest_access_version").unsigned().default("1");
            table.jsonb("meta").nullable();
            table.timestamps();
            table.soft_deletes();
            table.unique(["sequence_scope", "number"]);
            table
                .index(["assignee_type", "assignee_id", "status"])
                .name("tickets_assignee_status_index");
            table
                .index(["requester_type", "requester_id", "created_at"])
                .name("tickets_requester_created_index");
            table
                .index(["project_type", "project_id", "status"])
                .name("tickets_project_status_index");
        })
        .await
}
