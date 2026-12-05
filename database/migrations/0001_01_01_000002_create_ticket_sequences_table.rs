//! Reference counters and advisory lock rows (the PHP twin's `0002_create_ticket_sequences_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_sequences", |table| {
            table.id();
            table.string("scope").length(191).unique();
            table.big_integer("next_number").unsigned().default("1");
            table.timestamps();
        })
        .await
}
