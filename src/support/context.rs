//! Who triggered the transition lifecycle is applying right now (the PHP `TransitionContext`):
//! automations run as the system, so the triggering actor and the automation travel here,
//! scoped around the apply and read by the `LifecycleTransitioning` listener.

use std::future::Future;

use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::Automation;

/// The actor and automation of the transition in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transition {
    pub actor: Option<ModelRef>,
    pub automation: Option<Automation>,
    pub reason: Option<String>,
}

tokio::task_local! {
    static CURRENT: Transition;
}

/// Runs `work` with `transition` as the context.
pub(crate) async fn run<F: Future>(transition: Transition, work: F) -> F::Output {
    CURRENT.scope(transition, work).await
}

/// The context of the transition in flight, if any.
pub(crate) fn current() -> Option<Transition> {
    CURRENT.try_with(Clone::clone).ok()
}
