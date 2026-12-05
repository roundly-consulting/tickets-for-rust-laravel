//! The package's listeners (the PHP `Listeners` namespace).

use comments_for_rust_laravel::Comment;
use comments_for_rust_laravel::events::CommentMentioned;
use laravel::event::Event;
use laravel::model::Model;
use lifecycle_for_rust_laravel::events::{LifecycleTransitioned, LifecycleTransitioning};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TicketsConfig;
use crate::enums::NotificationType;
use crate::error::TicketsError;
use crate::events::{
    TicketAssigned, TicketClosed, TicketCreated, TicketDueSoon, TicketMentioned, TicketMerged, TicketNoteAdded,
    TicketOverdue, TicketReopened, TicketReplied, TicketResolved,
};
use crate::models::Ticket;
use crate::notifications::{self, CLOSED, NotificationDetail, REOPENED, RESOLVED, recipients};
use crate::support::{comments, status, visibility, watch};

/// Lifecycle → tickets, before the state is written (the PHP `OnTicketTransitioning`).
pub(crate) async fn transitioning(event: Event<LifecycleTransitioning>) -> laravel::Result<()> {
    Ok(Box::pin(status::transitioning(&event)).await?)
}

/// Lifecycle → tickets, after the state is written (the PHP `OnTicketTransitioned`).
pub(crate) async fn transitioned(event: Event<LifecycleTransitioned>) -> laravel::Result<()> {
    Ok(Box::pin(status::transitioned(&event)).await?)
}

/// A mention in a ticket's message becomes `TicketMentioned`, only for someone who may read
/// it: an agent for an internal note, anyone who can view the ticket for a public reply (the
/// PHP `OnCommentMentioned`). Mentions on other subjects pass straight through.
pub(crate) async fn comment_mentioned(event: Event<CommentMentioned>) -> laravel::Result<()> {
    Ok(Box::pin(mentioned(&event)).await?)
}

async fn mentioned(event: &CommentMentioned) -> Result<(), TicketsError> {
    let mention = &event.mention;
    let Some(mentioned) = mention
        .mentionable_type
        .clone()
        .zip(mention.mentionable_id)
        .map(|(kind, id)| ModelRef::new(kind, id))
    else {
        return Ok(());
    };
    let Some(comment) = Comment::query().find(mention.comment_id).await? else {
        return Ok(());
    };
    if comment.commentable_type != <Ticket as Model>::META.morph {
        return Ok(());
    }
    let Some(ticket) = Ticket::query()
        .filter(Ticket::kept())
        .find(comment.commentable_id)
        .await?
    else {
        return Ok(());
    };
    let may_read = if comments::is_internal(&comment) {
        Box::pin(visibility::is_agent_for(Some(&mentioned), &ticket)).await
    } else {
        Box::pin(visibility::can_view(Some(&mentioned), &ticket)).await
    };
    if !may_read {
        return Ok(());
    }
    if TicketsConfig::current().auto_watch_mentioned.0 {
        Box::pin(watch::watch(&ticket, &mentioned, true)).await?;
    }
    laravel::event::dispatch(TicketMentioned {
        ticket,
        comment,
        mentioned,
    })
    .await?;
    Ok(())
}

// Notifications (the PHP `SendTicketNotifications`), after the change commits -----------------

fn detail() -> NotificationDetail {
    NotificationDetail::default()
}

pub(crate) async fn created(event: Event<TicketCreated>) -> laravel::Result<()> {
    let to = Box::pin(recipients::created(&event.ticket)).await;
    Box::pin(notifications::send(
        NotificationType::Created,
        &event.ticket,
        to,
        detail(),
    ))
    .await;
    Ok(())
}

pub(crate) async fn assigned(event: Event<TicketAssigned>) -> laravel::Result<()> {
    let to = Box::pin(recipients::assigned(
        &event.ticket,
        &event.assignee,
        event.actor.as_ref(),
    ))
    .await;
    let detail = NotificationDetail {
        assignee: Some(event.assignee.clone()),
        ..detail()
    };
    Box::pin(notifications::send(
        NotificationType::Assigned,
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

pub(crate) async fn replied(event: Event<TicketReplied>) -> laravel::Result<()> {
    let to = Box::pin(recipients::replied(&event.ticket, event.role, event.actor.as_ref())).await;
    let detail = NotificationDetail {
        comment: Some(event.comment.id),
        ..detail()
    };
    Box::pin(notifications::send(
        notifications::reply_type(event.role),
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

pub(crate) async fn note_added(event: Event<TicketNoteAdded>) -> laravel::Result<()> {
    let to = Box::pin(recipients::note_added(&event.ticket, event.actor.as_ref())).await;
    let detail = NotificationDetail {
        comment: Some(event.comment.id),
        ..detail()
    };
    Box::pin(notifications::send(
        NotificationType::NoteAdded,
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

pub(crate) async fn mention_notice(event: Event<TicketMentioned>) -> laravel::Result<()> {
    let to = Box::pin(recipients::mentioned(&event.ticket, &event.comment, &event.mentioned)).await;
    let detail = NotificationDetail {
        comment: Some(event.comment.id),
        ..detail()
    };
    Box::pin(notifications::send(
        NotificationType::Mentioned,
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

async fn status_changed(ticket: &Ticket, change: &str, actor: Option<&ModelRef>) {
    let to = Box::pin(recipients::status_changed(ticket, actor)).await;
    let detail = NotificationDetail {
        change: Some(change.to_owned()),
        ..detail()
    };
    Box::pin(notifications::send(NotificationType::StatusChanged, ticket, to, detail)).await;
}

pub(crate) async fn resolved(event: Event<TicketResolved>) -> laravel::Result<()> {
    Box::pin(status_changed(&event.ticket, RESOLVED, event.actor.as_ref())).await;
    Ok(())
}

pub(crate) async fn closed(event: Event<TicketClosed>) -> laravel::Result<()> {
    // A merge closes its source: TicketMerged tells the requester about that instead.
    if event.ticket.merged_into_id.is_none() {
        Box::pin(status_changed(&event.ticket, CLOSED, event.actor.as_ref())).await;
    }
    Ok(())
}

pub(crate) async fn reopened(event: Event<TicketReopened>) -> laravel::Result<()> {
    Box::pin(status_changed(&event.ticket, REOPENED, event.actor.as_ref())).await;
    Ok(())
}

pub(crate) async fn overdue(event: Event<TicketOverdue>) -> laravel::Result<()> {
    let to = Box::pin(recipients::due(&event.ticket)).await;
    let detail = NotificationDetail {
        due_at: Some(event.due_at),
        ..detail()
    };
    Box::pin(notifications::send(
        NotificationType::Overdue,
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

pub(crate) async fn due_soon(event: Event<TicketDueSoon>) -> laravel::Result<()> {
    let to = Box::pin(recipients::due(&event.ticket)).await;
    let detail = NotificationDetail {
        due_at: Some(event.due_at),
        ..detail()
    };
    Box::pin(notifications::send(
        NotificationType::DueSoon,
        &event.ticket,
        to,
        detail,
    ))
    .await;
    Ok(())
}

pub(crate) async fn merged(event: Event<TicketMerged>) -> laravel::Result<()> {
    let to = Box::pin(recipients::merged(&event.source, event.actor.as_ref())).await;
    let detail = NotificationDetail {
        target: Some(event.target.id),
        ..detail()
    };
    Box::pin(notifications::send(NotificationType::Merged, &event.source, to, detail)).await;
    Ok(())
}
