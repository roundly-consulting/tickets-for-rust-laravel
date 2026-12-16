//! The seams a host swaps by binding its own implementation (the PHP `Contracts\*`):
//! `app.instance_as(Arc::new(MyStrategy) as Arc<dyn AssignmentStrategy>)`.

use std::sync::Arc;

use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketCategory};
use crate::support::durations::Duration;

/// Picks the assignee of a new ticket filed without one.
#[async_trait]
pub trait AssignmentStrategy: Send + Sync {
    /// The assignee, or `None` to leave the ticket unassigned.
    async fn assignee_for(&self, ticket: &Ticket) -> Result<Option<ModelRef>, TicketsError>;
}

/// The default strategy: the nearest category default assignee up the category chain.
#[derive(Debug, Clone, Copy, Default)]
pub struct CategoryDefaultStrategy;

#[async_trait]
impl AssignmentStrategy for CategoryDefaultStrategy {
    async fn assignee_for(&self, ticket: &Ticket) -> Result<Option<ModelRef>, TicketsError> {
        let Some(category) = category_of(ticket).await? else {
            return Ok(None);
        };
        // PHP reads each node's `defaultAssignee` through `morphTo`: a default assignee whose row
        // is gone or trashed is `null` there, so the walk goes on to the ancestors.
        for node in Box::pin(crate::support::tree::chain(&category)).await? {
            if let Some(assignee) = node.default_assignee()
                && !Box::pin(crate::parties::is_gone(&assignee)).await
            {
                return Ok(Some(assignee));
            }
        }
        Ok(None)
    }
}

/// Computes the due date of a new ticket filed without one.
#[async_trait]
pub trait DueDateResolver: Send + Sync {
    /// The due date, or `None` for none.
    async fn due_at(&self, ticket: &Ticket) -> Result<Option<Timestamp>, TicketsError>;
}

/// The default resolver: now plus the nearest category `default_due_in` up the chain.
#[derive(Debug, Clone, Copy, Default)]
pub struct CategoryDueDateResolver;

#[async_trait]
impl DueDateResolver for CategoryDueDateResolver {
    async fn due_at(&self, ticket: &Ticket) -> Result<Option<Timestamp>, TicketsError> {
        let Some(category) = category_of(ticket).await? else {
            return Ok(None);
        };
        let offset = crate::support::tree::nearest(&category, |node| node.default_due_in.clone()).await?;
        // A date past the calendar is no due date (PHP's lies thousands of years ahead).
        Ok(offset
            .and_then(|offset| Duration::parse(&offset))
            .and_then(|interval| interval.after(crate::support::dates::now())))
    }
}

/// Locks a ticket's conversation while it is closed.
#[async_trait]
pub trait ConversationLock: Send + Sync {
    /// Locks the conversation.
    async fn lock(&self, ticket: &Ticket) -> Result<(), TicketsError>;
    /// Unlocks it.
    async fn unlock(&self, ticket: &Ticket) -> Result<(), TicketsError>;
    /// Whether it is locked.
    async fn is_locked(&self, ticket: &Ticket) -> Result<bool, TicketsError>;
}

/// The default lock: the comments package's subject lock.
#[derive(Debug, Clone, Copy, Default)]
pub struct CommentsConversationLock;

#[async_trait]
impl ConversationLock for CommentsConversationLock {
    async fn lock(&self, ticket: &Ticket) -> Result<(), TicketsError> {
        let comments = comments_for_rust_laravel::comments().await?;
        let subject = ticket.reference_ref();
        if !comments.is_locked(&subject).await? {
            comments.lock(&subject).await?;
        }
        Ok(())
    }

    async fn unlock(&self, ticket: &Ticket) -> Result<(), TicketsError> {
        let comments = comments_for_rust_laravel::comments().await?;
        let subject = ticket.reference_ref();
        if comments.is_locked(&subject).await? {
            comments.unlock(&subject).await?;
        }
        Ok(())
    }

    async fn is_locked(&self, ticket: &Ticket) -> Result<bool, TicketsError> {
        let comments = comments_for_rust_laravel::comments().await?;
        Ok(comments.is_locked(&ticket.reference_ref()).await?)
    }
}

/// Mints the link a guest opens a ticket with.
#[async_trait]
pub trait GuestLinkGenerator: Send + Sync {
    /// The link of `recipient` (a guest) to `ticket`.
    async fn link(&self, ticket: &Ticket, recipient: &ModelRef) -> Result<String, TicketsError>;
}

async fn category_of(ticket: &Ticket) -> Result<Option<TicketCategory>, TicketsError> {
    match ticket.category_id {
        Some(id) => Ok(TicketCategory::query().find(id).await?),
        None => Ok(None),
    }
}

/// The bound assignment strategy (the category default by default).
pub(crate) async fn assignment_strategy() -> Arc<dyn AssignmentStrategy> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn AssignmentStrategy>()
        .await
        .map_or_else(
            |_| Arc::new(CategoryDefaultStrategy) as Arc<dyn AssignmentStrategy>,
            Arc::from,
        )
}

/// The bound due-date resolver.
pub(crate) async fn due_date_resolver() -> Arc<dyn DueDateResolver> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn DueDateResolver>()
        .await
        .map_or_else(
            |_| Arc::new(CategoryDueDateResolver) as Arc<dyn DueDateResolver>,
            Arc::from,
        )
}

/// The bound conversation lock.
pub(crate) async fn conversation_lock() -> Arc<dyn ConversationLock> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn ConversationLock>()
        .await
        .map_or_else(
            |_| Arc::new(CommentsConversationLock) as Arc<dyn ConversationLock>,
            Arc::from,
        )
}

/// The default generator: a temporary signed URL to the guest route
/// (`GET {prefix}/tickets/guest/{ticket}?guest=…&v=…&expires=…&signature=…`), valid for
/// `TICKETS_GUEST_LINK_TTL`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SignedRouteLinkGenerator;

#[async_trait]
impl GuestLinkGenerator for SignedRouteLinkGenerator {
    async fn link(&self, ticket: &Ticket, recipient: &ModelRef) -> Result<String, TicketsError> {
        let config = crate::config::TicketsConfig::current();
        if !config.routes.0 || !config.guests.0 {
            return Err(TicketsError::InvalidConfiguration(
                package_toolkit_for_rust_laravel::config::ConfigError::invalid(
                    "tickets.routes.enabled",
                    if config.routes.0 { "on" } else { "off" },
                    "on, with tickets.guests.enabled on, for the default guest link generator — or bind your own GuestLinkGenerator",
                ),
            ));
        }
        let expires = config.link_expiry(crate::support::dates::now())?;
        let parameters = vec![
            ("ticket".to_owned(), ticket.reference.clone()),
            ("guest".to_owned(), ref_key(recipient)),
            ("v".to_owned(), ticket.guest_access_version.to_string()),
        ];
        Ok(laravel::url::temporary_signed_route(
            crate::http::guest::show,
            expires,
            parameters,
        )?)
    }
}

fn ref_key(reference: &ModelRef) -> String {
    crate::keys::ticket(&reference.id).map_or_else(String::new, |key| key.to_string())
}

/// The bound guest-link generator (the signed guest route by default).
pub(crate) async fn guest_link_generator() -> Arc<dyn GuestLinkGenerator> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn GuestLinkGenerator>()
        .await
        .map_or_else(
            |_| Arc::new(SignedRouteLinkGenerator) as Arc<dyn GuestLinkGenerator>,
            Arc::from,
        )
}
