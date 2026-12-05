//! Takes a ticket.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::actor;

use super::AssignTicket;

/// Assigns the ticket to the actor (the PHP `ClaimTicketAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ClaimTicket;

impl ClaimTicket {
    /// Claims the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidAssignee`] without an actor, or when the actor cannot take it.
    pub async fn execute(&self, ticket: Ticket, by: Option<ModelRef>, system: bool) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system).ok_or(TicketsError::InvalidAssignee {
            key_message: "assignee.no_actor",
            class: String::new(),
        })?;
        Box::pin(AssignTicket.execute(ticket, by.clone(), Some(by), false)).await
    }
}
