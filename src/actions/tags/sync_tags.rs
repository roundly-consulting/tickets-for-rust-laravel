//! Replaces a ticket's tags.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::TagInput;
use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::{actor, locks, tagging};

/// Makes the ticket's tags exactly the given ones (the PHP `SyncTagsAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SyncTags;

impl SyncTags {
    /// Syncs the tags.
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
            let wanted = Box::pin(tagging::resolve(tagging::scope(&ticket), &tags, true)).await?;
            ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let current = Box::pin(tagging::of(ticket.id)).await?;
            let add = wanted
                .iter()
                .filter(|(key, _)| !current.iter().any(|tag| tag.id == **key))
                .map(|(key, tag)| (*key, tag.clone()))
                .collect();
            let remove = current
                .into_iter()
                .filter(|tag| !wanted.contains_key(&tag.id))
                .map(|tag| (tag.id, tag))
                .collect();
            Box::pin(tagging::change(&mut ticket, add, remove, by.as_ref(), system)).await?;
            Ok(ticket)
        })
        .await
    }
}
