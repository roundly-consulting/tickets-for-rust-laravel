//! The facade surface: one seam every operation goes through.

use package_toolkit_for_rust_laravel::async_trait;

use crate::error::TicketsError;
use crate::operation::{Operation, Outcome};

/// Runs the package's operations. The manager and the handles build an [`Operation`] and hand
/// it here, so a bound [`TicketsFake`](crate::TicketsFake) sees every call.
#[async_trait]
pub trait TicketsApi: Send + Sync {
    /// Runs `operation`.
    ///
    /// # Errors
    ///
    /// The operation's.
    async fn perform(&self, operation: Operation) -> Result<Outcome, TicketsError>;
}
