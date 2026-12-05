//! Links two tickets.

use laravel::model::create;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::config::TicketsConfig;
use crate::enums::{ActivityType, LinkType};
use crate::error::TicketsError;
use crate::events::TicketLinked;
use crate::models::{Ticket, TicketLink};
use crate::parties::int_key;
use crate::support::{activity, actor, links, locks, outbox};

/// Links two tickets (the PHP `LinkTicketsAction`): a symmetric link is stored once; a parent
/// link allows one parent; an acyclic link refuses a cycle.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinkTickets;

pub(crate) fn invalid(key_message: &'static str, kind: LinkType, reference: &str) -> TicketsError {
    TicketsError::InvalidLink {
        key_message,
        kind: kind.as_str().to_owned(),
        reference: reference.to_owned(),
        max: 0,
    }
}

impl LinkTickets {
    /// Links the tickets (an existing link is returned as it is).
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidLink`]: itself, across projects, a second parent, a cycle.
    pub async fn execute(
        &self,
        ticket: Ticket,
        related: Ticket,
        kind: LinkType,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<TicketLink, TicketsError> {
        let by = actor::resolve(by, system);
        if ticket.id == related.id {
            return Err(invalid("link.self", kind, ""));
        }
        locks::transaction(async move || {
            if kind.is_acyclic() {
                Box::pin(locks::advisory(locks::LINKS)).await?;
            }
            let locked = Box::pin(locks::tickets_in_order(&[ticket.id, related.id])).await?;
            let find = |id: i64| locked.iter().find(|row| row.id == id).cloned();
            let (Some(ticket), Some(related)) = (find(ticket.id), find(related.id)) else {
                return Err(invalid("link.self", kind, ""));
            };
            if !TicketsConfig::current().links_cross_project.0
                && (ticket.project_type != related.project_type || ticket.project_id != related.project_id)
            {
                return Err(invalid("link.cross_project", kind, ""));
            }
            let (from, to) = links::stored(&ticket, &related, kind);
            if let Some(existing) = Box::pin(links::find(from.id, to.id, kind)).await? {
                return Ok(existing);
            }
            if kind == LinkType::ParentOf
                && TicketLink::query()
                    .filter(TicketLink::related_ticket_id.eq(to.id))
                    .filter(TicketLink::kind.eq(kind))
                    .exists()
                    .await?
            {
                return Err(invalid("link.second_parent", kind, &to.reference));
            }
            if kind.is_acyclic() && Box::pin(links::reaches(to.id, from.id, kind)).await? {
                return Err(invalid("link.cycle", kind, ""));
            }
            let link = create!(TicketLink {
                ticket_id: from.id,
                related_ticket_id: to.id,
                kind: kind,
                created_by_type: by.as_ref().map(|by| by.kind.clone()),
                created_by_id: by.as_ref().and_then(|by| int_key(&by.id)),
                created_at: Some(crate::support::dates::now()),
            })
            .await?;
            activity::record(
                from,
                ActivityType::Linked,
                by.as_ref(),
                activity::props([("link", json!(kind.as_str())), ("ticket", json!(to.reference))]),
                system,
                None,
            )
            .await?;
            activity::record(
                to,
                ActivityType::Linked,
                by.as_ref(),
                activity::props([("link", json!(kind.inverse())), ("ticket", json!(from.reference))]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketLinked {
                ticket: from.clone(),
                related: to.clone(),
                kind,
                actor: by.clone(),
            })
            .await?;
            Ok(link)
        })
        .await
    }
}
