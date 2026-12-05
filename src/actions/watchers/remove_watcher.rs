//! Removes a watcher.

use laravel::db;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketWatcherRemoved;
use crate::models::{Ticket, TicketWatcher};
use crate::parties::int_key;
use crate::support::{activity, actor, locks, outbox};

/// Removes a watcher (the PHP `RemoveWatcherAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoveWatcher;

impl RemoveWatcher {
    /// Removes the watcher.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] for a deleted ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        watcher: ModelRef,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let Some(id) = int_key(&watcher.id) else {
                return Ok(ticket);
            };
            let removed = db::table(<TicketWatcher as Model>::META.table)
                .filter(db::col("ticket_id").eq(ticket.id))
                .filter(db::col("watcher_type").eq(watcher.kind.clone()))
                .filter(db::col("watcher_id").eq(id))
                .delete()
                .await?;
            if removed == 0 {
                return Ok(ticket);
            }
            activity::record(
                &ticket,
                ActivityType::WatcherRemoved,
                by.as_ref(),
                activity::props([("watcher", activity::reference(&watcher))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketWatcherRemoved {
                ticket: ticket.clone(),
                watcher: watcher.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
