//! The facade root (the PHP `TicketsManager`): thin methods that build an [`Operation`] and
//! hand it to the bound [`TicketsApi`], plus handles for one ticket, a project and the
//! definitions.

mod accessors;
mod builders;
pub(crate) mod dispatch;
mod handle;
mod parts;
mod project;

use laravel::db::Builder;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

pub use accessors::{Categories, CategoryNode, Fields, Guests, Tags};
pub use builders::{CategoryBuilder, FieldBuilder, TicketBuilder};
pub use handle::TicketHandle;
pub use parts::{TicketAttachments, TicketFields, TicketLinks, TicketTags, TicketWatchers};
pub use project::ProjectTickets;

use crate::contract::TicketsApi;
use crate::data::{CreateTicket, SweepResult};
use crate::error::TicketsError;
use crate::models::Ticket;
use crate::operation::{Operation, Outcome};

/// The package's API: `tickets().create(…)`, `tickets().for_ticket(&ticket).assign(…)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TicketsManager;

#[async_trait]
impl TicketsApi for TicketsManager {
    async fn perform(&self, operation: Operation) -> Result<Outcome, TicketsError> {
        Box::pin(dispatch::run(operation)).await
    }
}

/// `Ok` inside a running application; outside one, the API answers
/// [`NoApplication`](package_toolkit_for_rust_laravel::app::NoApplication) instead of panicking.
pub(crate) fn running() -> Result<(), TicketsError> {
    Ok(package_toolkit_for_rust_laravel::app::ensure_running("tickets()")?)
}

/// Runs `operation` through the bound API (the fake, when one is bound).
pub(crate) async fn perform(operation: Operation) -> Result<Outcome, TicketsError> {
    running()?;
    match package_toolkit_for_rust_laravel::app::resolve::<dyn TicketsApi>().await {
        Ok(api) => api.perform(operation).await,
        Err(_) => Box::pin(dispatch::run(operation)).await,
    }
}

impl TicketsManager {
    /// A ticket builder.
    #[must_use]
    pub fn make(&self) -> TicketBuilder {
        TicketBuilder::default()
    }

    /// Files a ticket.
    ///
    /// # Errors
    ///
    /// As [`CreateTicket`](crate::actions::tickets::CreateTicket).
    pub async fn create(&self, data: CreateTicket) -> Result<Ticket, TicketsError> {
        Box::pin(perform(Operation::Create(data))).await?.into_ticket()
    }

    /// The ticket `reference` (trashed ones only `with_trashed`).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn find(&self, reference: &str, with_trashed: bool) -> Result<Option<Ticket>, TicketsError> {
        running()?;
        let mut query = Ticket::query().filter(Ticket::reference.eq(reference.to_owned()));
        if !with_trashed {
            query = query.filter(Ticket::kept());
        }
        Ok(query.first().await?)
    }

    /// The ticket `reference`, or [`TicketsError::TicketNotFound`].
    ///
    /// # Errors
    ///
    /// [`TicketsError::TicketNotFound`].
    pub async fn find_or_fail(&self, reference: &str, with_trashed: bool) -> Result<Ticket, TicketsError> {
        self.find(reference, with_trashed)
            .await?
            .ok_or_else(|| TicketsError::TicketNotFound {
                reference: reference.to_owned(),
            })
    }

    /// The handle of one ticket.
    #[must_use]
    pub fn for_ticket(&self, ticket: &Ticket) -> TicketHandle {
        TicketHandle::new(ticket.clone())
    }

    /// The handle of the ticket `reference`.
    ///
    /// # Errors
    ///
    /// [`TicketsError::TicketNotFound`].
    pub async fn for_reference(&self, reference: &str) -> Result<TicketHandle, TicketsError> {
        Ok(TicketHandle::new(self.find_or_fail(reference, false).await?))
    }

    /// The live tickets `user` may see (requester, watcher or agent), as a query.
    pub async fn visible_to(&self, user: &ModelRef) -> Builder<Ticket> {
        Ticket::query()
            .filter(Ticket::kept())
            .filter(Box::pin(crate::support::visibility::constrain(user)).await)
    }

    /// The ticket policy the JSON API asks (the bound [`TicketPolicy`](crate::TicketPolicy), else
    /// the shipped [`DefaultTicketPolicy`](crate::DefaultTicketPolicy)), for host code that asks
    /// the same rules: `policy.merge(&Viewer::user(user).await, &ticket).await`.
    ///
    /// # Errors
    ///
    /// Outside a running application.
    pub async fn policy(&self) -> Result<std::sync::Arc<dyn crate::TicketPolicy>, TicketsError> {
        running()?;
        Ok(crate::policy::bound().await)
    }

    /// The tickets of a project.
    #[must_use]
    pub fn project(&self, project: ModelRef) -> ProjectTickets {
        ProjectTickets::new(project)
    }

    /// Category definitions.
    #[must_use]
    pub const fn categories(&self) -> Categories {
        Categories
    }

    /// Custom field definitions.
    #[must_use]
    pub const fn fields(&self) -> Fields {
        Fields
    }

    /// Tags.
    #[must_use]
    pub const fn tags(&self) -> Tags {
        Tags
    }

    /// Guest requesters.
    #[must_use]
    pub const fn guests(&self) -> Guests {
        Guests
    }

    /// Flags overdue and due-soon tickets.
    ///
    /// # Errors
    ///
    /// As [`SweepDueDates`](crate::actions::due::SweepDueDates).
    pub async fn sweep(&self) -> Result<SweepResult, TicketsError> {
        Box::pin(perform(Operation::Sweep)).await?.into_sweep()
    }
}

/// The package's API.
#[must_use]
pub const fn tickets() -> TicketsManager {
    TicketsManager
}
