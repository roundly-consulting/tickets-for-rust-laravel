//! Attaches a file to a ticket.

use media_library_for_rust_laravel::Media;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::config::TicketsConfig;
use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketAttachmentAdded;
use crate::models::Ticket;
use crate::support::{activity, actor, locks, outbox};

/// Attaches a file (the PHP `AddAttachmentAction`), to the configured private bucket.
#[derive(Debug, Clone, Copy, Default)]
pub struct AddAttachment;

impl AddAttachment {
    /// Attaches the file.
    ///
    /// # Errors
    ///
    /// The media library's refusal (size, type), or [`TicketsError::Trashed`].
    pub async fn execute(
        &self,
        ticket: Ticket,
        file: AddMedia,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Media, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = ticket.clone();
            Box::pin(store(&mut ticket, file.clone(), by.as_ref(), system)).await
        })
        .await
    }
}

/// Attaches the file inside the caller's transaction.
pub(crate) async fn store(
    ticket: &mut Ticket,
    file: AddMedia,
    by: Option<&ModelRef>,
    system: bool,
) -> Result<Media, TicketsError> {
    *ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
    let bucket = TicketsConfig::current().bucket()?;
    let media = media_library_for_rust_laravel::media_library()
        .await?
        .add(file.to(ticket.reference_ref()).to_bucket(bucket))
        .await?;
    activity::record(
        ticket,
        ActivityType::AttachmentAdded,
        by,
        activity::props([
            ("media", json!(media.uuid.to_string())),
            ("name", json!(media.file_name)),
        ]),
        system,
        None,
    )
    .await?;
    outbox::record(TicketAttachmentAdded {
        ticket: ticket.clone(),
        media: media.clone(),
        actor: by.cloned(),
    })
    .await?;
    Ok(media)
}
