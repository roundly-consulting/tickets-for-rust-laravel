//! Voids every guest link of a ticket.

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::{access, actor, locks};

/// Voids every guest link minted so far (the PHP `RevokeGuestAccessAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RevokeGuestAccess;

impl RevokeGuestAccess {
    /// Bumps the guest access version.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Trashed`] for a deleted ticket.
    pub async fn execute(&self, ticket: Ticket, by: Option<ModelRef>, system: bool) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            Box::pin(access::bump(&mut ticket, by.as_ref(), system)).await?;
            Ok(ticket)
        })
        .await
    }
}
