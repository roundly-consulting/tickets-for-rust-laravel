//! Guest requesters; their fields live in the attributes tables (the PHP twin's
//! `0003_create_ticket_guests_table`).

use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ticket_guests", |table| {
            crate::keys::ticket_primary_key(table);
            table.timestamps();
            table.soft_deletes();
        })
        .await
}
