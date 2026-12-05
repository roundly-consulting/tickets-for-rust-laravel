//! Tags a ticket.

use indexmap::IndexMap;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::TagInput;
use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::{actor, locks, tagging};

/// Puts tags on a ticket (the PHP `AttachTagsAction`); names make free-form tags.
#[derive(Debug, Clone, Copy, Default)]
pub struct AttachTags;

impl AttachTags {
    /// Attaches the tags.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidTag`] for a bad or foreign tag.
    pub async fn execute(
        &self,
        ticket: Ticket,
        tags: Vec<TagInput>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = ticket.clone();
            let resolved = Box::pin(tagging::resolve(tagging::scope(&ticket), &tags, true)).await?;
            Box::pin(tagging::change(
                &mut ticket,
                resolved,
                IndexMap::new(),
                by.as_ref(),
                system,
            ))
            .await?;
            Ok(ticket)
        })
        .await
    }
}
