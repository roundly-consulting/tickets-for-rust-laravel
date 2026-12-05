//! Automations (the PHP `ApplyAutomationAction`): a lifecycle transition the package applies
//! as the system, skipped when the lifecycle would refuse it.

use lifecycle_for_rust_laravel::{LifecycleSubject, TransitionResult};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::Automation;
use crate::error::TicketsError;
use crate::models::Ticket;

use super::context::{self, Transition};

/// Applies the automation's transition when it is allowed now; `None` when it was skipped.
pub(crate) async fn apply(
    ticket: &Ticket,
    automation: Automation,
    trigger: Option<&ModelRef>,
    reason: Option<&str>,
) -> Result<Option<TransitionResult>, TicketsError> {
    let Some(transition) = crate::lifecycle::automation(automation) else {
        return Ok(None);
    };
    let transition = transition.as_str();
    let reason = reason.map_or_else(|| format!("automation:{}", automation.as_str()), str::to_owned);
    let handle = ticket.lifecycle(Some("status")).as_system().because(reason.clone());
    if !handle.can(transition).await?
        || Box::pin(super::start::refuse(ticket, transition)).await?
        || Box::pin(owes_fields(ticket, transition)).await?
    {
        return Ok(None);
    }
    let scope = Transition {
        actor: trigger.cloned(),
        automation: Some(automation),
        reason: Some(reason),
    };
    let applied = context::run(
        scope,
        super::outbox::level(async { handle.apply(transition).await.map_err(TicketsError::from) }),
    )
    .await?;
    Ok(Some(applied))
}

/// Whether the transition would leave a deferred state while required fields are missing.
async fn owes_fields(ticket: &Ticket, transition: &str) -> Result<bool, TicketsError> {
    if super::fields::defer_states().is_empty() {
        return Ok(false);
    }
    let Some(target) = crate::lifecycle::target(transition) else {
        return Ok(false);
    };
    Ok(super::fields::leaving(ticket.status.as_deref(), &target)
        && !super::fields::missing_required(ticket, None).await?.is_empty())
}
