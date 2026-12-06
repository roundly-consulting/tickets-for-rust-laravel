//! The API's permission checks: each asks the bound [`TicketPolicy`](crate::TicketPolicy) (the
//! PHP Gate policy of the ticket model), [`DefaultTicketPolicy`](crate::DefaultTicketPolicy) when
//! none is bound.

use comments_for_rust_laravel::Comment;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::Ticket;
use crate::policy::bound;
use crate::resources::Viewer;

pub(crate) async fn view_any(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.view_any(viewer).await
}

pub(crate) async fn view(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.view(viewer, ticket).await
}

pub(crate) async fn create(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.create(viewer).await
}

pub(crate) async fn update(viewer: &Viewer, ticket: &Ticket, attributes: &[&str]) -> Result<(), TicketsError> {
    bound().await.update(viewer, ticket, attributes).await
}

pub(crate) async fn delete(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.delete(viewer, ticket).await
}

pub(crate) async fn restore(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.restore(viewer, ticket).await
}

pub(crate) async fn transition(viewer: &Viewer, ticket: &Ticket, transition: Option<&str>) -> Result<(), TicketsError> {
    bound().await.transition(viewer, ticket, transition).await
}

pub(crate) async fn assign(viewer: &Viewer, ticket: &Ticket, assignee: Option<&ModelRef>) -> Result<(), TicketsError> {
    bound().await.assign(viewer, ticket, assignee).await
}

pub(crate) async fn unassign(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.unassign(viewer, ticket).await
}

pub(crate) async fn reply(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.reply(viewer, ticket).await
}

pub(crate) async fn note(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.note(viewer, ticket).await
}

pub(crate) async fn view_internal(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.view_internal(viewer, ticket).await
}

pub(crate) async fn update_comment(viewer: &Viewer, ticket: &Ticket, comment: &Comment) -> Result<(), TicketsError> {
    bound().await.update_comment(viewer, ticket, comment).await
}

pub(crate) async fn delete_comment(viewer: &Viewer, ticket: &Ticket, comment: &Comment) -> Result<(), TicketsError> {
    bound().await.delete_comment(viewer, ticket, comment).await
}

pub(crate) async fn manage_watchers(
    viewer: &Viewer,
    ticket: &Ticket,
    watcher: Option<&ModelRef>,
) -> Result<(), TicketsError> {
    bound().await.manage_watchers(viewer, ticket, watcher).await
}

pub(crate) async fn tag(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.tag(viewer, ticket).await
}

pub(crate) async fn link(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.link(viewer, ticket).await
}

pub(crate) async fn merge(viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
    bound().await.merge(viewer, ticket).await
}

pub(crate) async fn manage_categories(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.manage_categories(viewer).await
}

pub(crate) async fn manage_fields(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.manage_fields(viewer).await
}

pub(crate) async fn manage_tags(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.manage_tags(viewer).await
}

pub(crate) async fn view_tags(viewer: &Viewer) -> Result<(), TicketsError> {
    bound().await.view_tags(viewer).await
}
