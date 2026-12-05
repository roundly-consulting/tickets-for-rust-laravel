//! Writes custom field values.

use indexmap::IndexMap;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketFieldsChanged;
use crate::models::Ticket;
use crate::support::{activity, actor, fields, locks, outbox, visibility};

/// Writes custom field values (the PHP `SetFieldValuesAction`); a null clears. An agent or the
/// system owes every required field afterwards, unless the ticket's state defers them.
#[derive(Debug, Clone, Copy, Default)]
pub struct SetFieldValues;

impl SetFieldValues {
    /// Writes the values.
    ///
    /// # Errors
    ///
    /// [`TicketsError::FieldUnknown`], [`TicketsError::FieldNotEditable`] or
    /// [`TicketsError::Validation`] (keyed `fields.<key>`).
    pub async fn execute(
        &self,
        ticket: Ticket,
        values: IndexMap<String, Value>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let keys = Box::pin(fields::write(&ticket, &values, by.as_ref(), false)).await?;
            // An agent (or the system) writing fields owes every required one, the agent-only
            // ones a self-service ticket was filed without included, unless the state defers them.
            let agent = match &by {
                None => true,
                Some(by) => Box::pin(visibility::is_agent_for(Some(by), &ticket)).await,
            };
            if !fields::deferred(&ticket) && agent {
                Box::pin(fields::assert_required(&ticket, None)).await?;
            }
            if !keys.is_empty() {
                activity::record(
                    &ticket,
                    ActivityType::FieldsChanged,
                    by.as_ref(),
                    activity::props([("keys", json!(keys))]),
                    system,
                    None,
                )
                .await?;
                outbox::record(TicketFieldsChanged {
                    ticket: ticket.clone(),
                    keys,
                    actor: by.clone(),
                })
                .await?;
            }
            Ok(ticket)
        })
        .await
    }
}
