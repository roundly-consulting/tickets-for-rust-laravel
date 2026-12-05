//! Moves a ticket to another category.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketCategoryChanged;
use crate::models::Ticket;
use crate::support::{activity, actor, fields, input, locks, outbox};

/// Moves a ticket to another category, or out of every one (the PHP `ChangeCategoryAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeCategory;

impl ChangeCategory {
    /// Changes the category.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidCategory`], or the required fields the new category brings.
    pub async fn execute(
        &self,
        ticket: Ticket,
        category: Option<i64>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let to = match category {
                Some(id) => Some(
                    Box::pin(input::category(id, ticket.project_type.as_deref(), ticket.project_id))
                        .await?
                        .id,
                ),
                None => None,
            };
            let from = ticket.category_id;
            if from == to {
                return Ok(ticket);
            }
            update!(ticket { category_id: to }).await?;
            // The new category may bring required fields the ticket has no value for: owed now,
            // unless the ticket's state defers them.
            if !fields::deferred(&ticket) {
                Box::pin(fields::assert_required(&ticket, by.as_ref())).await?;
            }
            activity::record(
                &ticket,
                ActivityType::CategoryChanged,
                by.as_ref(),
                activity::props([("from", json!(from)), ("to", json!(to))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketCategoryChanged {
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
