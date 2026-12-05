//! Automatic and explicit watching (the PHP `AutoWatchAction`).

use laravel::db::{self, Values};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketWatcher};
use crate::parties::int_key;

/// Adds the watcher (`insert or ignore`); an explicit watch of an automatic watcher makes it
/// explicit. Returns whether a row was added.
///
/// The downgrade runs after the insert whatever a read saw (the PHP `AutoWatchAction`): a row
/// another request added meanwhile, which the insert ignored, is made explicit too.
pub(crate) async fn watch(ticket: &Ticket, watcher: &ModelRef, auto: bool) -> Result<bool, TicketsError> {
    let Some(id) = int_key(&watcher.id) else {
        return Ok(false);
    };
    let table = <TicketWatcher as Model>::META.table;
    let inserted = db::table(table)
        .insert_or_ignore(
            Values::new()
                .set("ticket_id", ticket.id)
                .set("watcher_type", watcher.kind.clone())
                .set("watcher_id", id)
                .set("auto", auto)
                .set("created_at", super::dates::now()),
        )
        .await?;
    if !auto {
        db::table(table)
            .filter(db::col("ticket_id").eq(ticket.id))
            .filter(db::col("watcher_type").eq(watcher.kind.clone()))
            .filter(db::col("watcher_id").eq(id))
            .filter(db::col("auto").eq(true))
            .update(Values::new().set("auto", false))
            .await?;
    }
    Ok(inserted > 0)
}
