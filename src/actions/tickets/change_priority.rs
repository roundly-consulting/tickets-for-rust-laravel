//! Changes a ticket's priority.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketPriorityChanged;
use crate::models::Ticket;
use crate::support::{activity, actor, input, locks, outbox};

/// Changes a ticket's priority (the PHP `ChangePriorityAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangePriority;

impl ChangePriority {
    /// Changes the priority.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] for a priority that is not configured.
    pub async fn execute(
        &self,
        ticket: Ticket,
        priority: &str,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        let to = Box::pin(input::priority(priority)).await?;
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let from = ticket.priority.clone();
            if from == to {
                return Ok(ticket);
            }
            update!(ticket { priority: to.clone() }).await?;
            activity::record(
                &ticket,
                ActivityType::PriorityChanged,
                by.as_ref(),
                activity::props([("from", json!(from)), ("to", json!(to))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketPriorityChanged {
                ticket: ticket.clone(),
                from: Some(from),
                to: to.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
