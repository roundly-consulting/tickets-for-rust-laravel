//! Trashes a ticket.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketDeleted;
use crate::models::Ticket;
use crate::support::{activity, actor, locks, outbox};

/// Trashes a ticket (the PHP `DeleteTicketAction`, a soft delete).
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteTicket;

impl DeleteTicket {
    /// Trashes the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] when it already is.
    pub async fn execute(&self, ticket: Ticket, by: Option<ModelRef>, system: bool) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            update!(ticket {
                deleted_at: Some(crate::support::dates::now())
            })
            .await?;
            Box::pin(activity::record(
                &ticket,
                ActivityType::Deleted,
                by.as_ref(),
                serde_json::Map::new(),
                system,
                None,
            ))
            .await?;
            outbox::record(TicketDeleted {
                ticket: ticket.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
