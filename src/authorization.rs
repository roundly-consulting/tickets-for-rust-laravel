//! Who may do what: the host's abilities (`tickets.agent`, `tickets.assign`, `tickets.merge`,
//! `tickets.manage`) through a [`TicketsGate`], and which tickets an agent works on through an
//! [`AgentScope`].
//!
//! Laravel Rust has no string-named Gate abilities, so the host binds a [`TicketsGate`] that
//! answers them: `app.instance_as(Arc::new(MyGate) as Arc<dyn TicketsGate>)`. With none bound,
//! every ability is denied (the PHP undefined ability: fail closed).

use std::sync::Arc;

use laravel::db::Condition;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TicketsConfig;
use crate::models::Ticket;

/// Answers the host's ticket abilities for a user.
#[async_trait]
pub trait TicketsGate: Send + Sync {
    /// Whether `user` holds `ability` (`tickets.agent`, … as configured).
    async fn allows(&self, ability: &str, user: &ModelRef) -> bool;
}

/// Narrows the tickets an agent may work on: by project membership, team, region. Both methods
/// must agree: `allows` decides one ticket, `constrain` narrows a list. The default lets every
/// agent work on every ticket.
#[async_trait]
pub trait AgentScope: Send + Sync {
    /// Whether the agent may work on the ticket.
    async fn allows(&self, agent: &ModelRef, ticket: &Ticket) -> bool;

    /// The condition on `tickets` that keeps the tickets the agent may work on (`None`: all).
    async fn constrain(&self, agent: &ModelRef) -> Option<Condition>;

    /// Whether the scope lets every agent work on every ticket (the index skips it then).
    fn is_unrestricted(&self) -> bool {
        false
    }
}

/// Every agent works on every ticket.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnrestrictedAgentScope;

#[async_trait]
impl AgentScope for UnrestrictedAgentScope {
    async fn allows(&self, _agent: &ModelRef, _ticket: &Ticket) -> bool {
        true
    }

    async fn constrain(&self, _agent: &ModelRef) -> Option<Condition> {
        None
    }

    fn is_unrestricted(&self) -> bool {
        true
    }
}

/// The bound gate, if any.
pub(crate) async fn gate() -> Option<Arc<dyn TicketsGate>> {
    package_toolkit_for_rust_laravel::app::resolve::<dyn TicketsGate>()
        .await
        .ok()
        .map(Arc::from)
}

/// The bound agent scope (the unrestricted one by default).
pub(crate) async fn agent_scope() -> Arc<dyn AgentScope> {
    match package_toolkit_for_rust_laravel::app::resolve::<dyn AgentScope>().await {
        Ok(scope) => Arc::from(scope),
        Err(_) => Arc::new(UnrestrictedAgentScope),
    }
}

/// Whether `user` holds `ability` (an undefined one denies).
pub async fn allows(ability: &str, user: Option<&ModelRef>) -> bool {
    let Some(user) = user else {
        return false;
    };
    // Anything that cannot sign in (a guest, a team) never holds an ability.
    if !crate::parties::can_be_agent(user).await {
        return false;
    }
    match gate().await {
        Some(gate) => gate.allows(ability, user).await,
        None => false,
    }
}

/// Whether `user` is an agent: the agent ability.
pub async fn is_agent(user: Option<&ModelRef>) -> bool {
    let ability = TicketsConfig::current().ability_agent;
    allows(&ability, user).await
}
