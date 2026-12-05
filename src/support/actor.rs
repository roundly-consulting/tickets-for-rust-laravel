//! The acting user (the PHP `ActorResolver`): the user a host scopes with [`acting_as`] around
//! its own code. While `TICKETS_ACTOR_FROM_AUTH` is on, a call without an actor inside that scope
//! is attributed to it; an explicit actor or the system wins. Nothing else sets it: the package's
//! API passes its user explicitly, and work outside the scope (a job, a command) has none.

use std::future::Future;

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::config::TicketsConfig;

tokio::task_local! {
    static AUTHENTICATED: Option<ModelRef>;
}

/// Runs `work` with `user` as the authenticated user.
pub async fn acting_as<F: Future>(user: Option<ModelRef>, work: F) -> F::Output {
    AUTHENTICATED.scope(user, work).await
}

/// The actor: the explicit one, else (not as the system) the authenticated user.
pub(crate) fn resolve(actor: Option<ModelRef>, system: bool) -> Option<ModelRef> {
    if actor.is_some() || system || !TicketsConfig::current().actor_from_auth.0 {
        return actor;
    }
    AUTHENTICATED.try_with(Clone::clone).ok().flatten()
}
