//! The shipped rules of the PHP `TicketPolicy`, which [`DefaultTicketPolicy`](crate::DefaultTicketPolicy)
//! answers: who may do what to a ticket through the API. A refusal is `403` (`forbidden`); a
//! ticket the user may not see is `404` (`ticket_not_found`), so its existence never leaks.

use comments_for_rust_laravel::Comment;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::authorization;
use crate::config::TicketsConfig;
use crate::enums::StatusCategory;
use crate::error::TicketsError;
use crate::models::Ticket;
use crate::resources::Viewer;
use crate::support::{comments, visibility};

fn deny(allowed: bool) -> Result<(), TicketsError> {
    if allowed { Ok(()) } else { Err(TicketsError::Forbidden) }
}

async fn holds(viewer: &Viewer, ability: &str) -> bool {
    !viewer.guest && Box::pin(authorization::allows(ability, Some(&viewer.model))).await
}

/// The ticket is visible to the viewer, else `404`.
pub(crate) async fn view(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    if Box::pin(visibility::can_view(Some(&viewer.model), ticket)).await {
        Ok(())
    } else {
        Err(TicketsError::TicketNotFound {
            reference: ticket.reference.clone(),
        })
    }
}

/// Opens a ticket: self-service or an agent.
pub(crate) fn create(viewer: &Viewer) -> Result<(), TicketsError> {
    deny(TicketsConfig::current().self_service.0 || viewer.is_agent())
}

/// Changes the ticket's `attributes` (none: any of them).
pub(crate) async fn update(viewer: &Viewer, ticket: &Ticket, attributes: &[&str]) -> Result<(), TicketsError> {
    if viewer.is_agent_on(ticket).await {
        return Ok(());
    }
    let unresolved = ticket.status_category().is_none_or(StatusCategory::is_unresolved);
    if !visibility::is_requester(&viewer.model, ticket) || !unresolved {
        return Err(TicketsError::Forbidden);
    }
    let can_edit = TicketsConfig::current().requester_can_edit.0;
    if attributes.is_empty() {
        if can_edit {
            return Ok(());
        }
        let definitions = Box::pin(crate::tickets().for_ticket(ticket).fields().definitions()).await?;
        return deny(definitions.values().any(|field| field.requester_editable));
    }
    let editable: &[&str] = if can_edit {
        &["subject", "description", "fields"]
    } else {
        &["fields"]
    };
    deny(attributes.iter().all(|attribute| editable.contains(attribute)))
}

/// Deletes or restores the ticket: an agent on it with the manage ability.
pub(crate) async fn manage(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    let ability = TicketsConfig::current().ability_manage;
    deny(viewer.is_agent_on(ticket).await && holds(viewer, &ability).await)
}

/// Whether the requester side may run `transition` (any, with `None`).
pub(crate) async fn requester_may(user: &ModelRef, ticket: &Ticket, transition: Option<&str>) -> bool {
    let config = TicketsConfig::current();
    let on_side = visibility::is_requester(user, ticket)
        || (config.participants_can_transition.0
            && config.watchers_can_view.0
            && Box::pin(visibility::is_watcher(user, ticket)).await);
    if !on_side {
        return false;
    }
    let allowed = config.requester_transition_names().unwrap_or_default();
    transition.map_or(!allowed.is_empty(), |name| {
        allowed.iter().any(|allowed| allowed == name)
    })
}

/// Whether the viewer may run `transition` on the ticket.
pub(crate) async fn may_transition(viewer: &Viewer, ticket: &Ticket, transition: Option<&str>) -> bool {
    viewer.is_agent_on(ticket).await || requester_may(&viewer.model, ticket, transition).await
}

/// Runs `transition` on the ticket.
pub(crate) async fn transition(viewer: &Viewer, ticket: &Ticket, transition: Option<&str>) -> Result<(), TicketsError> {
    deny(may_transition(viewer, ticket, transition).await)
}

/// Assigns the ticket (to `assignee`, when known).
pub(crate) async fn assign(viewer: &Viewer, ticket: &Ticket, assignee: Option<&ModelRef>) -> Result<(), TicketsError> {
    if !viewer.is_agent_on(ticket).await {
        return Err(TicketsError::Forbidden);
    }
    if assignee.is_some_and(|assignee| viewer.is(assignee)) {
        return Ok(());
    }
    let ability = TicketsConfig::current().ability_assign;
    deny(holds(viewer, &ability).await)
}

/// Unassigns the ticket: its assignee, or an agent with the assign ability.
pub(crate) async fn unassign(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    if !viewer.is_agent_on(ticket).await {
        return Err(TicketsError::Forbidden);
    }
    let holds_it = ticket.assignee().is_some_and(|assignee| viewer.is(&assignee));
    let ability = TicketsConfig::current().ability_assign;
    deny(holds_it || holds(viewer, &ability).await)
}

/// Replies on the ticket: anyone who sees it, while it isn't closed (`409`).
pub(crate) async fn reply(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    view(viewer, ticket).await?;
    if ticket.status_category() == Some(StatusCategory::Closed) {
        return Err(TicketsError::Closed {
            reference: ticket.reference.clone(),
        });
    }
    Ok(())
}

/// Agent-only work on the ticket: notes, internal views, tags, links.
pub(crate) async fn agent(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    deny(viewer.is_agent_on(ticket).await)
}

/// Edits or deletes `comment`: an agent, or the author of a public reply.
pub(crate) async fn comment(viewer: &Viewer, ticket: &Ticket, comment: &Comment) -> Result<(), TicketsError> {
    if viewer.is_agent_on(ticket).await {
        return Ok(());
    }
    let owns = !comments::is_internal(comment)
        && comment.actor_type.as_deref() == Some(viewer.model.kind.as_str())
        && comment.actor_id.is_some()
        && comment.actor_id == crate::parties::int_key(&viewer.model.id)
        && visibility::can_view(Some(&viewer.model), ticket).await;
    deny(owns)
}

/// Manages the ticket's watchers (`watcher`: the one added or removed).
pub(crate) async fn watchers(viewer: &Viewer, ticket: &Ticket, watcher: Option<&ModelRef>) -> Result<(), TicketsError> {
    if viewer.is_agent_on(ticket).await {
        return Ok(());
    }
    deny(watcher.is_some_and(|watcher| viewer.is(watcher)) && visibility::can_view(Some(&viewer.model), ticket).await)
}

/// Merges the ticket: an agent on it with the merge ability.
pub(crate) async fn merge(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    let ability = TicketsConfig::current().ability_merge;
    deny(viewer.is_agent_on(ticket).await && holds(viewer, &ability).await)
}

/// Manages categories, fields and tags: the manage ability.
pub(crate) async fn administer(viewer: &Viewer) -> Result<(), TicketsError> {
    let ability = TicketsConfig::current().ability_manage;
    deny(holds(viewer, &ability).await)
}

/// Lists the tags: agents.
pub(crate) fn view_tags(viewer: &Viewer) -> Result<(), TicketsError> {
    deny(viewer.is_agent())
}
