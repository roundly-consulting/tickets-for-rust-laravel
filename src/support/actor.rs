//! The acting user (the PHP `ActorResolver`): the request's authenticated user that the
//! [`ActorFromAuth`] middleware took, or the user a host scopes with [`acting_as`] around its own
//! code. While `TICKETS_ACTOR_FROM_AUTH` is on, a call without an actor inside that scope is
//! attributed to it; an explicit actor or the system wins. The package's API passes its user
//! explicitly, and work outside the scope (a job, a command) has none.

use std::fmt;
use std::future::Future;
use std::marker::PhantomData;

use laravel::auth::Authenticatable;
use laravel::http::{Middleware, Next, Request, Response};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};

use crate::config::TicketsConfig;

tokio::task_local! {
    static AUTHENTICATED: Option<ModelRef>;
}

/// Runs `work` with `user` as the authenticated user.
pub async fn acting_as<F: Future>(user: Option<ModelRef>, work: F) -> F::Output {
    AUTHENTICATED.scope(user, work).await
}

/// Route middleware that makes the request's authenticated `U` the actor of every tickets call the
/// request makes without its own `by(..)` (the PHP `tickets.actor.from_auth`). A guest leaves the
/// actor empty; a system call has none.
///
/// The user is the one the guard that authenticates `U` gives (PHP's `tickets.actor.guard`). It
/// holds for the request's own future only: a queued job or a task the request spawns gets no
/// actor from it, as a PHP job has no authenticated user.
pub struct ActorFromAuth<U> {
    user: PhantomData<fn() -> U>,
}

impl<U> ActorFromAuth<U> {
    /// The middleware.
    #[must_use]
    pub const fn new() -> Self {
        Self { user: PhantomData }
    }
}

impl<U> Default for ActorFromAuth<U> {
    fn default() -> Self {
        Self::new()
    }
}

impl<U> Clone for ActorFromAuth<U> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<U> fmt::Debug for ActorFromAuth<U> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("ActorFromAuth").finish()
    }
}

impl<U> Middleware for ActorFromAuth<U>
where
    U: Authenticatable + Model,
    U::Key: Into<RefKey>,
{
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let actor = if TicketsConfig::current().actor_from_auth.0 {
            request.user::<U>().await?.map(|user| ModelRef::of(&user))
        } else {
            None
        };
        Ok(AUTHENTICATED.scope(actor, next.run(request)).await)
    }
}

/// The actor: the explicit one, else (not as the system) the authenticated user.
pub(crate) fn resolve(actor: Option<ModelRef>, system: bool) -> Option<ModelRef> {
    if actor.is_some() || system || !TicketsConfig::current().actor_from_auth.0 {
        return actor;
    }
    AUTHENTICATED.try_with(Clone::clone).ok().flatten()
}
