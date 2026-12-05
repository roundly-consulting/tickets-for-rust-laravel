//! Automatic and explicit watching (the PHP `AutoWatchAction`).

use laravel::db::{self, Values};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketWatcher};
use crate::parties::int_key;

/// Adds the watcher (`insert or ignore`); an explicit watch of an automatic watcher makes it
/// explicit. Returns whether a row was added.
pub(crate) async fn watch(ticket: &Ticket, watcher: &ModelRef, auto: bool) -> Result<bool, TicketsError> {
    let Some(id) = int_key(&watcher.id) else {
        return Ok(false);
    };
    let existing = TicketWatcher::query()
        .filter(TicketWatcher::ticket_id.eq(ticket.id))
        .filter(TicketWatcher::watcher_type.eq(watcher.kind.clone()))
        .filter(TicketWatcher::watcher_id.eq(id))
        .first()
        .await?;
    if let Some(row) = existing {
        if !auto && row.auto {
            db::table(<TicketWatcher as Model>::META.table)
                .filter(db::col("id").eq(row.id))
                .update(Values::new().set("auto", false))
                .await?;
        }
        return Ok(false);
    }
    let values = Values::new()
        .set("ticket_id", ticket.id)
        .set("watcher_type", watcher.kind.clone())
        .set("watcher_id", id)
        .set("auto", auto)
        .set("created_at", super::dates::now());
    let inserted = Box::pin(db::transaction(async |_tx| {
        db::table(<TicketWatcher as Model>::META.table).insert(values).await
    }))
    .await;
    match inserted {
        Ok(_) => Ok(true),
        Err(error) if db::is_unique_violation(&error) => Ok(false),
        Err(error) => Err(error.into()),
    }
}
