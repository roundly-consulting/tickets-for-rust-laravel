//! Adds a watcher.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketWatcherAdded;
use crate::models::Ticket;
use crate::support::{activity, actor, locks, outbox, watch};

/// Adds a watcher (the PHP `AddWatcherAction`); an automatic watcher becomes an explicit one.
#[derive(Debug, Clone, Copy, Default)]
pub struct AddWatcher;

impl AddWatcher {
    /// Adds the watcher.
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
            let mut ticket = ticket.clone();
            Box::pin(store(&mut ticket, &watcher, by.as_ref(), system)).await?;
            Ok(ticket)
        })
        .await
    }
}

/// Adds the watcher inside the caller's transaction.
pub(crate) async fn store(
    ticket: &mut Ticket,
    watcher: &ModelRef,
    by: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    *ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
    if !watch::watch(ticket, watcher, false).await? {
        return Ok(());
    }
    activity::record(
        ticket,
        ActivityType::WatcherAdded,
        by,
        activity::props([("watcher", activity::reference(watcher))]),
        system,
        None,
    )
    .await?;
    outbox::record(TicketWatcherAdded {
        ticket: ticket.clone(),
        watcher: watcher.clone(),
        actor: by.cloned(),
    })
    .await?;
    Ok(())
}
