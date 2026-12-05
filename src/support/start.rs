//! Blockers preventing a start (the PHP `StartBlockers` + `GuardTicketStartAction`).

use laravel::db;
use laravel::model::Model;

use crate::config::TicketsConfig;
use crate::enums::{LinkType, StatusCategory};
use crate::error::TicketsError;
use crate::lifecycle::{TicketLifecycle, category};
use crate::models::{Ticket, TicketLink};

/// Whether a move from `from` to `to` starts the ticket (enters an active state from a
/// non-active one) while blockers prevent starts.
pub(crate) fn guards(from: Option<&str>, to: &str) -> bool {
    TicketsConfig::current().links_blockers_prevent_start.0
        && category(Some(to)) == Some(StatusCategory::Active)
        && category(from) != Some(StatusCategory::Active)
}

/// The references of the unresolved tickets blocking the ticket, by key.
pub(crate) async fn of(ticket: &Ticket) -> Result<Vec<String>, TicketsError> {
    let blockers = db::table(<TicketLink as Model>::META.table)
        .select(["ticket_id"])
        .filter(db::col("related_ticket_id").eq(ticket.id))
        .filter(db::col("type").eq(LinkType::Blocks.as_str()));
    Ok(Ticket::query()
        .filter(Ticket::id.is_in(blockers))
        .filter(Ticket::kept())
        .filter(Ticket::status.is_in(TicketLifecycle::states_in(&StatusCategory::unresolved())))
        .order_by(Ticket::id.asc())
        .pluck(Ticket::reference)
        .await?)
}

/// Whether the automation transition must be skipped: it would start a blocked ticket.
pub(crate) async fn refuse(ticket: &Ticket, transition: &str) -> Result<bool, TicketsError> {
    if !TicketsConfig::current().links_blockers_prevent_start.0 {
        return Ok(false);
    }
    let Some(target) = TicketLifecycle::target(transition) else {
        return Ok(false);
    };
    Ok(guards(ticket.status.as_deref(), target) && !of(ticket).await?.is_empty())
}

/// Refuses a start while blockers are unresolved.
pub(crate) async fn guard(ticket: &Ticket, from: Option<&str>, to: &str) -> Result<(), TicketsError> {
    if !guards(from, to) {
        return Ok(());
    }
    let blockers = Box::pin(of(ticket)).await?;
    if blockers.is_empty() {
        return Ok(());
    }
    Err(TicketsError::Blocked {
        reference: ticket.reference.clone(),
        blockers,
    })
}
