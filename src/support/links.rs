//! The link graph (the PHP `LinkGraph`): stored direction of a link, finding one, and the
//! depth-capped cycle check.

use std::collections::BTreeSet;

use crate::config::TicketsConfig;
use crate::enums::LinkType;
use crate::error::TicketsError;
use crate::keys::TicketId;
use crate::models::{Ticket, TicketLink};

/// The stored `(from, to)` of a link: a symmetric link is stored once, lower key first.
pub(crate) fn stored<'a>(ticket: &'a Ticket, related: &'a Ticket, kind: LinkType) -> (&'a Ticket, &'a Ticket) {
    if kind.is_symmetric() && related.id < ticket.id {
        (related, ticket)
    } else {
        (ticket, related)
    }
}

/// The link row `from` → `to` of `kind`.
pub(crate) async fn find(from: TicketId, to: TicketId, kind: LinkType) -> Result<Option<TicketLink>, TicketsError> {
    Ok(TicketLink::query()
        .filter(TicketLink::ticket_id.eq(from))
        .filter(TicketLink::related_ticket_id.eq(to))
        .filter(TicketLink::kind.eq(kind))
        .first()
        .await?)
}

/// Whether `from` is reachable from `to` along `kind` links (a new `from → to` link would close
/// a cycle). Refuses a chain deeper than the configured maximum.
pub(crate) async fn reaches(to: TicketId, from: TicketId, kind: LinkType) -> Result<bool, TicketsError> {
    let mut frontier = vec![to];
    let mut seen: BTreeSet<TicketId> = frontier.iter().copied().collect();
    let max = TicketsConfig::current().max_link_depth().unwrap_or(50);
    let mut depth = 0;
    while !frontier.is_empty() {
        if depth >= max {
            return Err(TicketsError::InvalidLink {
                key_message: "link.too_deep",
                kind: String::new(),
                reference: String::new(),
                max,
            });
        }
        let next_keys: Vec<TicketId> = TicketLink::query()
            .filter(TicketLink::ticket_id.is_in(frontier.clone()))
            .filter(TicketLink::kind.eq(kind))
            .pluck(TicketLink::related_ticket_id)
            .await?;
        let mut next = Vec::new();
        for key in next_keys {
            if key == from {
                return Ok(true);
            }
            if seen.insert(key) {
                next.push(key);
            }
        }
        frontier = next;
        depth += 1;
    }
    Ok(false)
}
