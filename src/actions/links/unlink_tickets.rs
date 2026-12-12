//! Removes a link between two tickets.

use laravel::db;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::{ActivityType, LinkType};
use crate::error::TicketsError;
use crate::events::TicketUnlinked;
use crate::models::{Ticket, TicketLink};
use crate::support::{activity, actor, links, locks, outbox};

use super::link_tickets::invalid;

/// Removes the link of `kind` between two tickets, either direction (the PHP
/// `UnlinkTicketsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UnlinkTickets;

impl UnlinkTickets {
    /// Unlinks the tickets.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidLink`] (`link.not_linked`) when they are not linked so.
    pub async fn execute(
        &self,
        ticket: Ticket,
        related: Ticket,
        kind: LinkType,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let locked = Box::pin(locks::tickets_in_order(&[ticket.id, related.id])).await?;
            let find = |id: crate::keys::TicketId| locked.iter().find(|row| row.id == id).cloned();
            let (Some(ticket), Some(related)) = (find(ticket.id), find(related.id)) else {
                return Err(invalid("link.not_linked", kind, &related.reference));
            };
            let (mut from, mut to) = links::stored(&ticket, &related, kind);
            let mut link = Box::pin(links::find(from.id, to.id, kind)).await?;
            if link.is_none() && !kind.is_symmetric() {
                (from, to) = (&related, &ticket);
                link = Box::pin(links::find(from.id, to.id, kind)).await?;
            }
            let Some(link) = link else {
                return Err(invalid("link.not_linked", kind, &related.reference));
            };
            db::table(<TicketLink as Model>::META.table)
                .filter(db::col("id").eq(link.id))
                .delete()
                .await?;
            activity::record(
                from,
                ActivityType::Unlinked,
                by.as_ref(),
                activity::props([("link", json!(kind.as_str())), ("ticket", json!(to.reference))]),
                system,
                None,
            )
            .await?;
            activity::record(
                to,
                ActivityType::Unlinked,
                by.as_ref(),
                activity::props([("link", json!(kind.inverse())), ("ticket", json!(from.reference))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketUnlinked {
                ticket: from.clone(),
                related: to.clone(),
                kind,
                actor: by.clone(),
            })
            .await?;
            Ok(ticket.clone())
        })
        .await
    }
}
