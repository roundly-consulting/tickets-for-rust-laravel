//! Moves a ticket through its lifecycle.

use lifecycle_for_rust_laravel::enums::DenialCode;
use lifecycle_for_rust_laravel::{LifecycleError, LifecycleSubject, TransitionResult};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::TransitionData;
use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::context::{self, Transition};
use crate::support::{actor, locks, outbox};

/// Applies a lifecycle transition (the PHP `TransitionTicketAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct TransitionTicket;

impl TransitionTicket {
    /// Applies the transition.
    ///
    /// # Errors
    ///
    /// [`TicketsError::UnknownTransition`] for a name the lifecycle lacks, the lifecycle's
    /// denial, [`TicketsError::Blocked`] for a blocked start, or the required fields a deferred
    /// state owes.
    pub async fn execute(
        &self,
        ticket: Ticket,
        data: TransitionData,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<TransitionResult, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let mut handle = ticket.lifecycle(Some("status"));
            handle = if system {
                handle.as_system()
            } else {
                match &by {
                    Some(by) => handle.by_ref(by.clone()),
                    None => handle,
                }
            };
            if let Some(reason) = &data.reason {
                handle = handle.because(reason.clone());
            }
            let handle = handle.with(data.payload.clone());
            let scope = Transition {
                actor: by.clone(),
                automation: None,
                reason: data.reason.clone(),
            };
            let applied = Box::pin(context::run(
                scope,
                outbox::level(async { handle.apply(&data.transition).await.map_err(TicketsError::from) }),
            ))
            .await;
            match applied {
                Err(TicketsError::Lifecycle(LifecycleError::TransitionDenied(decision)))
                    if decision
                        .denials
                        .iter()
                        .any(|denial| denial.code == DenialCode::UnknownTransition.as_str()) =>
                {
                    Err(TicketsError::UnknownTransition {
                        transition: data.transition.clone(),
                    })
                }
                other => other,
            }
        })
        .await
    }
}
