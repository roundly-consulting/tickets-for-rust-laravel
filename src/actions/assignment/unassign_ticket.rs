//! Unassigns a ticket.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketUnassigned;
use crate::models::Ticket;
use crate::support::{activity, actor, locks, outbox};

/// Removes the ticket's assignee (the PHP `UnassignTicketAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UnassignTicket;

impl UnassignTicket {
    /// Unassigns the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] for a deleted ticket.
    pub async fn execute(&self, ticket: Ticket, by: Option<ModelRef>, system: bool) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let Some(from) = ticket.assignee() else {
                return Ok(ticket);
            };
            // The former assignee, when its row still exists.
            let previous = Box::pin(crate::parties::load(&from)).await?.map(|_| from.clone());
            update!(ticket {
                assignee_type: None,
                assignee_id: None,
                assigned_at: None,
            })
            .await?;
            activity::record(
                &ticket,
                ActivityType::Unassigned,
                by.as_ref(),
                activity::props([("from", activity::reference(&from))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketUnassigned {
                ticket: ticket.clone(),
                assignee: previous,
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
