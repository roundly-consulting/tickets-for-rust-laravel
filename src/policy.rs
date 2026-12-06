//! The API's permission rules (the PHP `TicketPolicy`): a [`TicketPolicy`] the host may bind in
//! place of the shipped [`DefaultTicketPolicy`] (PHP's `tickets.authorization.policy` class swap),
//! and ask itself through [`TicketsManager::policy`](crate::TicketsManager::policy) (what
//! `TICKETS_REGISTER_POLICY` puts behind `$user->can(...)`).
//!
//! `Ok(())` allows; a refusal is [`TicketsError::Forbidden`] (`403`), a ticket the viewer may not
//! see is [`TicketsError::TicketNotFound`] (`404`, so its existence never leaks), and a reply to a
//! Closed ticket is [`TicketsError::Closed`] (`409`). The shipped rules read the bound
//! [`TicketsGate`](crate::TicketsGate) abilities and the [`AgentScope`](crate::AgentScope).

use std::sync::Arc;

use comments_for_rust_laravel::Comment;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::http::rules;
use crate::models::Ticket;
use crate::resources::Viewer;

/// The ticket abilities the JSON API asks (the PHP `TicketPolicy` methods). Every method has the
/// shipped rule as its default, so a host overrides only what it changes, as a PHP subclass does.
///
/// Bind one with `app.instance_as(Arc::new(MyPolicy) as Arc<dyn TicketPolicy>)`.
///
/// ```no_run
/// use std::sync::Arc;
///
/// use laravel::foundation::ApplicationBuilder;
/// use tickets_for_rust_laravel::resources::Viewer;
/// use tickets_for_rust_laravel::{DefaultTicketPolicy, Ticket, TicketPolicy, TicketsError, async_trait};
///
/// /// Merging is for agents on the ticket only, ability or not; the rest is the shipped policy.
/// pub struct AppTicketPolicy;
///
/// #[async_trait]
/// impl TicketPolicy for AppTicketPolicy {
///     async fn merge(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
///         DefaultTicketPolicy.note(viewer, ticket).await
///     }
/// }
///
/// pub fn bind(app: ApplicationBuilder) -> ApplicationBuilder {
///     app.with_services(|app| {
///         app.instance_as(Arc::new(AppTicketPolicy) as Arc<dyn TicketPolicy>);
///     })
/// }
/// ```
#[async_trait]
pub trait TicketPolicy: Send + Sync {
    /// Lists tickets, categories and fields: anyone signed in (the lists hold only what they may
    /// view).
    ///
    /// # Errors
    ///
    /// A refusal.
    async fn view_any(&self, _viewer: &Viewer) -> Result<(), TicketsError> {
        Ok(())
    }

    /// Sees the ticket: an agent the agent scope allows, the requester, or a watcher
    /// (`TICKETS_WATCHERS_CAN_VIEW`).
    ///
    /// # Errors
    ///
    /// [`TicketsError::TicketNotFound`] for anyone else.
    async fn view(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::view(viewer, ticket).await
    }

    /// Opens a ticket: anyone signed in with `TICKETS_SELF_SERVICE`, agents always.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn create(&self, viewer: &Viewer) -> Result<(), TicketsError> {
        rules::create(viewer)
    }

    /// Changes `attributes` (`subject`, `description`, `priority`, `category`, `due_at`,
    /// `requester`, `fields`, `attachments`; none = anything at all): an agent anything, the
    /// requester the subject and description (`TICKETS_REQUESTER_CAN_EDIT`) and their editable
    /// fields while the ticket is unresolved.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`], or a database error.
    async fn update(&self, viewer: &Viewer, ticket: &Ticket, attributes: &[&str]) -> Result<(), TicketsError> {
        rules::update(viewer, ticket, attributes).await
    }

    /// Deletes the ticket: an agent on it with the manage ability.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn delete(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::manage(viewer, ticket).await
    }

    /// Restores the ticket: as [`delete`](Self::delete).
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn restore(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::manage(viewer, ticket).await
    }

    /// Runs `transition` (`None`: any): an agent any the lifecycle allows, the requester (a
    /// watcher too, with `TICKETS_PARTICIPANTS_CAN_TRANSITION`) the requester transitions. The
    /// API's list of a ticket's transitions asks this per transition.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn transition(&self, viewer: &Viewer, ticket: &Ticket, transition: Option<&str>) -> Result<(), TicketsError> {
        rules::transition(viewer, ticket, transition).await
    }

    /// Assigns the ticket (to `assignee`, when known): an agent with the assign ability, or any
    /// agent taking it themselves.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn assign(&self, viewer: &Viewer, ticket: &Ticket, assignee: Option<&ModelRef>) -> Result<(), TicketsError> {
        rules::assign(viewer, ticket, assignee).await
    }

    /// Unassigns the ticket: an agent with the assign ability, or the agent holding it.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn unassign(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::unassign(viewer, ticket).await
    }

    /// Replies: whoever may view the ticket, until it is Closed.
    ///
    /// # Errors
    ///
    /// [`TicketsError::TicketNotFound`], or [`TicketsError::Closed`].
    async fn reply(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::reply(viewer, ticket).await
    }

    /// Posts an internal note: agents on the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn note(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::agent(viewer, ticket).await
    }

    /// Sees the internal thread: agents on the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn view_internal(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::agent(viewer, ticket).await
    }

    /// Edits `comment`: an agent any, anyone else their own public reply.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn update_comment(&self, viewer: &Viewer, ticket: &Ticket, comment: &Comment) -> Result<(), TicketsError> {
        rules::comment(viewer, ticket, comment).await
    }

    /// Deletes `comment`: as [`update_comment`](Self::update_comment).
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn delete_comment(&self, viewer: &Viewer, ticket: &Ticket, comment: &Comment) -> Result<(), TicketsError> {
        rules::comment(viewer, ticket, comment).await
    }

    /// Adds or removes `watcher`: an agent anyone, a viewer of the ticket themselves.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn manage_watchers(
        &self,
        viewer: &Viewer,
        ticket: &Ticket,
        watcher: Option<&ModelRef>,
    ) -> Result<(), TicketsError> {
        rules::watchers(viewer, ticket, watcher).await
    }

    /// Tags the ticket (also the bulk tag action): agents on it.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn tag(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::agent(viewer, ticket).await
    }

    /// Lists, adds and removes the ticket's links: agents on it (the API asks for both tickets).
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn link(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::agent(viewer, ticket).await
    }

    /// Merges the ticket: an agent on it with the merge ability (the API asks for both tickets).
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn merge(&self, viewer: &Viewer, ticket: &Ticket) -> Result<(), TicketsError> {
        rules::merge(viewer, ticket).await
    }

    /// Manages categories: the manage ability.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn manage_categories(&self, viewer: &Viewer) -> Result<(), TicketsError> {
        rules::administer(viewer).await
    }

    /// Manages custom fields: the manage ability.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn manage_fields(&self, viewer: &Viewer) -> Result<(), TicketsError> {
        rules::administer(viewer).await
    }

    /// Manages tag definitions: the manage ability.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn manage_tags(&self, viewer: &Viewer) -> Result<(), TicketsError> {
        rules::administer(viewer).await
    }

    /// Lists the tags: agents.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Forbidden`].
    async fn view_tags(&self, viewer: &Viewer) -> Result<(), TicketsError> {
        rules::view_tags(viewer)
    }
}

/// The shipped rules (the PHP `TicketPolicy` as it ships).
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultTicketPolicy;

impl TicketPolicy for DefaultTicketPolicy {}

/// The bound policy, the shipped one when none is bound.
pub(crate) async fn bound() -> Arc<dyn TicketPolicy> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn TicketPolicy>()
        .await
        .map_or_else(|_| Arc::new(DefaultTicketPolicy) as Arc<dyn TicketPolicy>, Arc::from)
}
