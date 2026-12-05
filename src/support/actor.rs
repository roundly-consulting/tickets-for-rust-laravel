//! The acting user of the current request (the PHP `ActorResolver`): the HTTP layer scopes it
//! around a request when `TICKETS_ACTOR_FROM_AUTH` is on; an explicit actor or the system wins,
//! and nothing outside a request (a job, a command) inherits it.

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
