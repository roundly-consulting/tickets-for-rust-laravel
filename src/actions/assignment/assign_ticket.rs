//! Assigns a ticket.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::config::TicketsConfig;
use crate::enums::{ActivityType, Automation};
use crate::error::TicketsError;
use crate::events::TicketAssigned;
use crate::models::Ticket;
use crate::parties;
use crate::support::{activity, actor, automation, locks, outbox, watch};

/// Assigns a ticket (the PHP `AssignTicketAction`) and opens a new one.
#[derive(Debug, Clone, Copy, Default)]
pub struct AssignTicket;

impl AssignTicket {
    /// Assigns the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidAssignee`] for a model that cannot take the ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        assignee: ModelRef,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let assignee = Box::pin(parties::assert_assignable(&assignee, &ticket)).await?;
            let key = Some(crate::keys::host_key(&assignee)?);
            if ticket.assignee_type.as_deref() == Some(assignee.kind.as_str()) && ticket.assignee_id == key {
                return Ok(ticket);
            }
            let from = ticket.assignee().map_or(Value::Null, |from| activity::reference(&from));
            update!(ticket {
                assignee_type: Some(assignee.kind.clone()),
                assignee_id: key,
                assigned_at: Some(crate::support::dates::now()),
            })
            .await?;
            activity::record(
                &ticket,
                ActivityType::Assigned,
                by.as_ref(),
                activity::filtered([("from", from), ("to", activity::reference(&assignee))]),
                system,
                None,
            )
            .await?;
            if TicketsConfig::current().auto_watch_assignee.0 {
                Box::pin(watch::watch(&ticket, &assignee, true)).await?;
            }
            outbox::record(TicketAssigned {
                ticket: ticket.clone(),
                assignee,
                actor: by.clone(),
            })
            .await?;
            // A no-op from any state its transition cannot leave.
            if Box::pin(automation::apply(&ticket, Automation::Assigned, by.as_ref(), None))
                .await?
                .is_some()
            {
                ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            }
            Ok(ticket)
        })
        .await
    }
}
