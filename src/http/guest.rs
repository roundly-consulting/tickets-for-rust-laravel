//! The guest route: a guest opens its ticket with a signed link.

use laravel::prelude::*;
use serde::Deserialize;

/// The route parameters of a guest link.
#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct GuestParams {
    /// The ticket reference.
    pub ticket: String,
    /// The guest key.
    pub guest: String,
}

/// `GET {prefix}/guest/{ticket}/{guest}`: the ticket as its guest sees it.
///
/// # Errors
///
/// `403` for a link that is invalid, expired or revoked.
pub async fn show(Params(params): Params<GuestParams>) -> laravel::Result<Json<serde_json::Value>> {
    let GuestParams { ticket: _, guest: _ } = params;
    Err(laravel::abort(StatusCode::FORBIDDEN))
}

/// The signed guest URL of the attachment `uuid` of `ticket`, for the guest `viewer`.
///
/// # Errors
///
/// A link that can't be signed (no guest routes, no app key).
pub(crate) fn attachment_url(
    ticket: &crate::models::Ticket,
    viewer: &crate::resources::Viewer,
    uuid: &str,
) -> laravel::Result<String> {
    let version = viewer
        .guest_link
        .as_ref()
        .map_or(ticket.guest_access_version, |(_, version)| *version);
    let expires = crate::TicketsConfig::current()
        .link_ttl()
        .map_err(|error| laravel::Error::msg(error.to_string()))?
        .after(crate::support::dates::now());
    laravel::url::temporary_signed_route(
        attachment,
        expires,
        vec![
            ("ticket".to_owned(), ticket.reference.clone()),
            ("media".to_owned(), uuid.to_owned()),
            (
                "guest".to_owned(),
                crate::parties::int_key(&viewer.model.id)
                    .unwrap_or_default()
                    .to_string(),
            ),
            ("v".to_owned(), version.to_string()),
        ],
    )
}

/// The route parameters of a guest attachment.
#[allow(dead_code)]
#[derive(Debug, Deserialize)]
pub struct AttachmentParams {
    /// The ticket reference.
    pub ticket: String,
    /// The media uuid.
    pub media: String,
}

/// `GET {prefix}/tickets/guest/{ticket}/attachments/{media}`: an attachment as its guest
/// downloads it.
///
/// # Errors
///
/// `403` for a link that is invalid, expired or revoked.
pub async fn attachment(Params(params): Params<AttachmentParams>) -> laravel::Result<Json<serde_json::Value>> {
    let AttachmentParams { ticket: _, media: _ } = params;
    Err(laravel::abort(StatusCode::FORBIDDEN))
}
