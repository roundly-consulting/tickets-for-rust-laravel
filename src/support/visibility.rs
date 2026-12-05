//! Who may see a ticket (the PHP `TicketVisibility`): an agent the agent scope lets work on it,
//! its requester, or (with `TICKETS_WATCHERS_CAN_VIEW`) one of its watchers. One source of truth
//! for the policy's `view`, the `visible_to` condition and every reader.

use laravel::db::{self, Condition};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::authorization;
use crate::config::TicketsConfig;
use crate::models::{Ticket, TicketWatcher};
use crate::parties::int_key;

/// Whether `user` may see the ticket.
pub(crate) async fn can_view(user: Option<&ModelRef>, ticket: &Ticket) -> bool {
    let Some(user) = user else {
        return false;
    };
    Box::pin(is_agent_for(Some(user), ticket)).await
        || is_requester(user, ticket)
        || (TicketsConfig::current().watchers_can_view.0 && Box::pin(is_watcher(user, ticket)).await)
}

/// An agent whom the agent scope lets work on the ticket.
pub(crate) async fn is_agent_for(user: Option<&ModelRef>, ticket: &Ticket) -> bool {
    let Some(user) = user else {
        return false;
    };
    Box::pin(authorization::is_agent(Some(user))).await
        && Box::pin(authorization::agent_scope()).await.allows(user, ticket).await
}

/// Whether `user` requested the ticket.
pub(crate) fn is_requester(user: &ModelRef, ticket: &Ticket) -> bool {
    ticket.requester_type == user.kind && int_key(&user.id) == Some(ticket.requester_id)
}

/// Whether `user` watches the ticket.
pub(crate) async fn is_watcher(user: &ModelRef, ticket: &Ticket) -> bool {
    let Some(id) = int_key(&user.id) else {
        return false;
    };
    TicketWatcher::query()
        .filter(TicketWatcher::ticket_id.eq(ticket.id))
        .filter(TicketWatcher::watcher_type.eq(user.kind.clone()))
        .filter(TicketWatcher::watcher_id.eq(id))
        .exists()
        .await
        .unwrap_or(false)
}

/// The condition keeping the tickets `user` may see: the agent branch (narrowed by the agent
/// scope), the requester branch and the watcher branch, OR-ed.
pub(crate) async fn constrain(user: &ModelRef) -> Condition {
    let mut branches: Vec<Condition> = Vec::new();
    if Box::pin(authorization::is_agent(Some(user))).await {
        branches.push(
            authorization::agent_scope()
                .await
                .constrain(user)
                .await
                .unwrap_or_else(|| db::all(Vec::<Condition>::new())),
        );
    }
    let Some(id) = int_key(&user.id) else {
        return db::any(branches);
    };
    branches.push(Ticket::requester_type.eq(user.kind.clone()) & Ticket::requester_id.eq(id));
    if TicketsConfig::current().watchers_can_view.0 {
        branches.push(
            Ticket::id.is_in(
                db::table(<TicketWatcher as Model>::META.table)
                    .select(["ticket_id"])
                    .filter(db::col("watcher_type").eq(user.kind.clone()))
                    .filter(db::col("watcher_id").eq(id)),
            ),
        );
    }
    db::any(branches)
}

/// The tickets `user` works on as an agent, as a condition: `None` when that is every ticket
/// (an agent under the unrestricted scope); no ticket for someone without the agent ability.
pub(crate) async fn agent_tickets(user: &ModelRef) -> Option<Condition> {
    if !authorization::is_agent(Some(user)).await {
        return Some(db::any(Vec::<Condition>::new()));
    }
    let scope = Box::pin(authorization::agent_scope()).await;
    if scope.is_unrestricted() {
        return None;
    }
    Some(
        scope
            .constrain(user)
            .await
            .unwrap_or_else(|| db::all(Vec::<Condition>::new())),
    )
}
