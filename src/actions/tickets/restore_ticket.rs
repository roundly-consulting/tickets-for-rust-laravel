//! Restores a trashed ticket.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketRestored;
use crate::models::Ticket;
use crate::support::{activity, actor, locks, outbox};

/// Restores a trashed ticket (the PHP `RestoreTicketAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreTicket;

impl RestoreTicket {
    /// Restores the ticket (a live one is returned as it is).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, ticket: Ticket, by: Option<ModelRef>, system: bool) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, true)).await?;
            if !ticket.trashed() {
                return Ok(ticket);
            }
            update!(ticket { deleted_at: None }).await?;
            Box::pin(activity::record(
                &ticket,
                ActivityType::Restored,
                by.as_ref(),
                serde_json::Map::new(),
                system,
                None,
            ))
            .await?;
            outbox::record(TicketRestored {
                ticket: ticket.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
