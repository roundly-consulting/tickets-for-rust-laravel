//! The ticket's attachment bucket (the PHP `AttachmentBucket`).

use media_library_for_rust_laravel::Media;

use crate::config::TicketsConfig;
use crate::error::TicketsError;
use crate::models::Ticket;

/// The ticket's attachments, in bucket order.
pub(crate) async fn all(ticket: &Ticket) -> Result<Vec<Media>, TicketsError> {
    let bucket = TicketsConfig::current().bucket()?;
    Ok(media_library_for_rust_laravel::media_library()
        .await?
        .media_of(Some(ticket.reference_ref()), &bucket)
        .await?)
}

/// The attachment `uuid` of the ticket.
pub(crate) async fn owned(ticket: &Ticket, uuid: &str) -> Result<Media, TicketsError> {
    let not_found = || TicketsError::AttachmentNotFound {
        media: uuid.to_owned(),
        reference: ticket.reference.clone(),
    };
    // PostgreSQL types the column as uuid and refuses to compare anything else with it.
    let parsed: laravel::str::Uuid = uuid.parse().map_err(|_| not_found())?;
    all(ticket)
        .await?
        .into_iter()
        .find(|media| media.uuid == parsed)
        .ok_or_else(not_found)
}

/// A message's attachments (in the comments bucket).
pub(crate) async fn of_comment(comment: &comments_for_rust_laravel::Comment) -> Result<Vec<Media>, TicketsError> {
    let bucket = comments_for_rust_laravel::CommentsConfig::current().attachments_bucket();
    let owner = package_toolkit_for_rust_laravel::reference::ModelRef::new(
        <comments_for_rust_laravel::Comment as laravel::model::Model>::META.morph,
        comment.id,
    );
    Ok(media_library_for_rust_laravel::media_library()
        .await?
        .media_of(Some(owner), &bucket)
        .await?)
}
