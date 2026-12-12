//! Mints a guest link.

use laravel::db;
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::keys;
use crate::models::{Ticket, TicketGuest};
use crate::support::guests;

/// Mints the link a guest opens the ticket with (the PHP `IssueGuestLinkAction`), for the
/// guest requester or a given guest watcher.
#[derive(Debug, Clone, Copy, Default)]
pub struct IssueGuestLink;

impl IssueGuestLink {
    /// Mints the link.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] for a deleted ticket, [`TicketsError::GuestAccessDenied`] when
    /// the recipient is no guest recipient of the ticket.
    pub async fn execute(&self, mut ticket: Ticket, guest: Option<ModelRef>) -> Result<String, TicketsError> {
        if ticket.trashed() {
            return Err(TicketsError::Trashed {
                reference: ticket.reference,
            });
        }
        let denied = || TicketsError::GuestAccessDenied {
            key_message: "guest.not_a_recipient",
            reference: ticket.reference.clone(),
        };
        let recipient = match guest {
            Some(guest) => {
                if guest.kind != <TicketGuest as Model>::META.morph {
                    return Err(denied());
                }
                keys::ticket(&guest.id).ok_or_else(denied)?
            }
            None => Box::pin(guests::requester(&ticket)).await?.ok_or_else(denied)?.id,
        };
        if !guests::is_recipient(&ticket, recipient).await? {
            return Err(denied());
        }
        // The stored version, never a stale copy: a link minted with a revoked version would be
        // dead on arrival.
        let stored: Option<i64> = db::table(<Ticket as Model>::META.table)
            .filter(db::col("id").eq(ticket.id))
            .value("guest_access_version")
            .await?;
        if let Some(version) = stored {
            ticket.guest_access_version = version;
        }
        let recipient = ModelRef::new(<TicketGuest as Model>::META.morph, keys::ticket_ref(&recipient));
        Box::pin(crate::contracts::guest_link_generator())
            .await
            .link(&ticket, &recipient)
            .await
    }
}
