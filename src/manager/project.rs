//! One project's tickets (the PHP `ProjectTickets`).

use indexmap::IndexMap;
use laravel::db::Builder;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use super::accessors::{Categories, CategoryNode, Tags};
use super::builders::TicketBuilder;
use super::handle::TicketHandle;
use crate::error::TicketsError;
use crate::models::{Ticket, TicketTag};
use crate::support::fields::{self, FieldDefinition};
use crate::support::references;

/// A project's tickets, categories, tags and fields: `tickets().project(team)`.
#[derive(Debug, Clone)]
pub struct ProjectTickets {
    project: ModelRef,
}

impl ProjectTickets {
    pub(crate) const fn new(project: ModelRef) -> Self {
        Self { project }
    }

    /// The project.
    #[must_use]
    pub const fn project(&self) -> &ModelRef {
        &self.project
    }

    /// A ticket builder filing into the project.
    #[must_use]
    pub fn make(&self) -> TicketBuilder {
        TicketBuilder::default().project(Some(self.project.clone()))
    }

    /// The project's live tickets, as a query.
    ///
    /// # Errors
    ///
    /// A bad project key.
    pub fn tickets(&self) -> Result<Builder<Ticket>, TicketsError> {
        let (kind, id) = references::morph(Some(&self.project))?;
        Ok(Ticket::query()
            .filter(Ticket::kept())
            .filter(Ticket::project_type.eq(kind.unwrap_or_default()))
            .filter(Ticket::project_id.eq(id.unwrap_or_else(crate::keys::zero_host))))
    }

    /// The project's live ticket `reference`.
    ///
    /// # Errors
    ///
    /// A bad project key or a database error.
    pub async fn find(&self, reference: &str) -> Result<Option<Ticket>, TicketsError> {
        Ok(self
            .tickets()?
            .filter(Ticket::reference.eq(reference.to_owned()))
            .first()
            .await?)
    }

    /// The handle of the project's ticket `reference`.
    ///
    /// # Errors
    ///
    /// [`TicketsError::TicketNotFound`] for a ticket of another project.
    pub async fn for_reference(&self, reference: &str) -> Result<TicketHandle, TicketsError> {
        let ticket = self
            .find(reference)
            .await?
            .ok_or_else(|| TicketsError::TicketNotFound {
                reference: reference.to_owned(),
            })?;
        Ok(TicketHandle::new(ticket))
    }

    /// The project's category tree (the global categories included).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn categories(&self) -> Result<Vec<CategoryNode>, TicketsError> {
        Categories.tree(Some(&self.project)).await
    }

    /// The project's tags (the global ones included).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn tags(&self) -> Result<Vec<TicketTag>, TicketsError> {
        Tags.all(Some(&self.project)).await
    }

    /// The active fields the project's tickets (in `category`) get.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn fields(&self, category: Option<i64>) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
        let (kind, id) = references::morph(Some(&self.project))?;
        Box::pin(fields::for_scope(kind.as_deref(), id, category, true)).await
    }
}
