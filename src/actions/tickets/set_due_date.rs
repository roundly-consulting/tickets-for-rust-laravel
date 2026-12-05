//! Sets a ticket's due date.

use laravel::model::update;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketDueDateChanged;
use crate::models::Ticket;
use crate::support::{activity, actor, dates, locks, outbox};

/// Sets or clears a ticket's due date (the PHP `SetDueDateAction`), re-arming the due
/// reminders.
#[derive(Debug, Clone, Copy, Default)]
pub struct SetDueDate;

impl SetDueDate {
    /// Sets the due date (whole seconds).
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] for a deleted ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        due_at: Option<Timestamp>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        let to = due_at.map(dates::whole_second);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let from = ticket.due_at;
            if from == to {
                return Ok(ticket);
            }
            update!(ticket {
                due_at: to,
                due_soon_notified_at: None,
                overdue_notified_at: None,
            })
            .await?;
            activity::record(
                &ticket,
                ActivityType::DueChanged,
                by.as_ref(),
                activity::props([
                    ("from", dates::iso_option(from).map_or(Value::Null, Value::from)),
                    ("to", dates::iso_option(to).map_or(Value::Null, Value::from)),
                ]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketDueDateChanged {
                ticket: ticket.clone(),
                from,
                to,
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
