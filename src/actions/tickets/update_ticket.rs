//! Changes a ticket.

use laravel::db::{self, Values};
use laravel::model::{Model, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::data::UpdateTicket as UpdateTicketData;
use crate::enums::{ActivityType, ActivityVisibility};
use crate::error::TicketsError;
use crate::events::TicketUpdated;
use crate::models::Ticket;
use crate::support::{activity, actor, input, locks, outbox};

use super::{ChangeCategory, ChangePriority, ChangeRequester, SetDueDate};

/// Changes a ticket's subject, description, metadata, priority, category, due date and
/// requester (the PHP `UpdateTicketAction`), each change with its own entry and event.
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateTicket;

impl UpdateTicket {
    /// Applies the changes.
    ///
    /// # Errors
    ///
    /// The input errors of each change.
    pub async fn execute(
        &self,
        ticket: Ticket,
        data: UpdateTicketData,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        let subject = data.subject.as_deref().map(input::subject).transpose()?;
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let mut changed: Vec<String> = Vec::new();
            if let Some(subject) = subject.clone().filter(|subject| *subject != ticket.subject) {
                update!(ticket { subject: subject }).await?;
                changed.push("subject".to_owned());
            }
            if let Some(description) = data
                .description
                .clone()
                .filter(|description| *description != ticket.description)
            {
                update!(ticket {
                    description: description
                })
                .await?;
                changed.push("description".to_owned());
            }
            let visible = changed.clone();
            if let Some(meta) = &data.meta {
                let current = ticket.meta.clone().unwrap_or_else(|| json!({}));
                let given = Value::Object(meta.clone());
                if sorted(&given) != sorted(&current) {
                    let stored = if meta.is_empty() { None } else { Some(given) };
                    if visible.is_empty() {
                        // The host's metadata alone: a plain write, no `updated_at`.
                        db::table(<Ticket as Model>::META.table)
                            .filter(db::col("id").eq(ticket.id))
                            .update(Values::new().set("meta", stored.clone()))
                            .await?;
                        ticket.meta = stored;
                    } else {
                        update!(ticket { meta: stored }).await?;
                    }
                    changed.push("meta".to_owned());
                }
            }
            if !changed.is_empty() {
                if !visible.is_empty() {
                    activity::record(
                        &ticket,
                        ActivityType::Updated,
                        by.as_ref(),
                        activity::props([("changed", json!(visible))]),
                        system,
                        None,
                    )
                    .await?;
                }
                // The host's metadata is its own business: its change is an agent-only entry.
                if changed.iter().any(|column| column == "meta") {
                    activity::record(
                        &ticket,
                        ActivityType::Updated,
                        by.as_ref(),
                        activity::props([("changed", json!(["meta"]))]),
                        system,
                        Some(ActivityVisibility::Internal),
                    )
                    .await?;
                }
                outbox::record(TicketUpdated {
                    ticket: ticket.clone(),
                    changed,
                    actor: by.clone(),
                })
                .await?;
            }
            if let Some(priority) = &data.priority {
                ticket = Box::pin(ChangePriority.execute(ticket, priority, by.clone(), system)).await?;
            }
            if let Some(category) = data.category {
                ticket = Box::pin(ChangeCategory.execute(ticket, category, by.clone(), system)).await?;
            }
            if let Some(due_at) = data.due_at {
                ticket = Box::pin(SetDueDate.execute(ticket, due_at, by.clone(), system)).await?;
            }
            if let Some(requester) = data.requester.clone() {
                ticket = Box::pin(ChangeRequester.execute(ticket, requester, by.clone(), system)).await?;
            }
            Ok(ticket)
        })
        .await
    }
}

/// The value with every object's keys sorted (lists keep their order).
fn sorted(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            Value::Object(keys.into_iter().map(|key| (key.clone(), sorted(&map[key]))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        other => other.clone(),
    }
}
