//! Removes a file from a ticket.

use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketAttachmentRemoved;
use crate::models::Ticket;
use crate::support::{activity, actor, attachments, locks, outbox};

/// Deletes one of the ticket's attachments (the PHP `RemoveAttachmentAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RemoveAttachment;

impl RemoveAttachment {
    /// Removes the attachment with `uuid`.
    ///
    /// # Errors
    ///
    /// [`TicketsError::AttachmentNotFound`] when it is not one of the ticket's attachments.
    pub async fn execute(
        &self,
        ticket: Ticket,
        uuid: String,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let owned = Box::pin(attachments::owned(&ticket, &uuid)).await?;
            Box::pin(media_library_for_rust_laravel::media_library())
                .await?
                .delete(&owned)
                .await?;
            activity::record(
                &ticket,
                ActivityType::AttachmentRemoved,
                by.as_ref(),
                activity::props([
                    ("media", json!(owned.uuid.to_string())),
                    ("name", json!(owned.file_name)),
                ]),
                system,
                None,
            )
            .await?;
            outbox::record(TicketAttachmentRemoved {
                ticket: ticket.clone(),
                media: owned,
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}
