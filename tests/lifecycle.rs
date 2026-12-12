//! A host's own ticket lifecycle (the PHP `tickets.lifecycle` swap). The lifecycle is one per
//! process, so this file is its own test binary.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![recursion_limit = "256"]

mod common;

use laravel::testing::prelude::*;
use lifecycle_for_rust_laravel::{Definition, LifecycleBuilder};
use tickets_for_rust_laravel::data::TransitionData;
use tickets_for_rust_laravel::enums::{Automation, StatusCategory, TicketStatus};
use tickets_for_rust_laravel::{TicketLifecycle, TicketLifecycleDefinition, tickets, validate_lifecycle};

use common::r;

/// The shipped lifecycle plus `escalate`; assignment no longer opens a ticket.
#[derive(Debug, Clone, Copy)]
struct Desk;

impl Definition for Desk {
    fn name(&self) -> String {
        "DeskLifecycle".to_owned()
    }

    fn define(&self, lifecycle: &mut LifecycleBuilder) {
        TicketLifecycle.define(lifecycle);
        lifecycle
            .transition("escalate")
            .from([TicketStatus::New, TicketStatus::Open])
            .to(TicketStatus::InProgress)
            .allow_system();
    }
}

impl TicketLifecycleDefinition for Desk {
    fn automation(&self, hook: Automation) -> Option<String> {
        match hook {
            Automation::Assigned => None,
            other => TicketLifecycle::automation(other).map(str::to_owned),
        }
    }
}

/// An automation naming a transition the lifecycle lacks.
#[derive(Debug, Clone, Copy)]
struct Broken;

impl Definition for Broken {
    fn define(&self, lifecycle: &mut LifecycleBuilder) {
        TicketLifecycle.define(lifecycle);
    }
}

impl TicketLifecycleDefinition for Broken {
    fn automation(&self, hook: Automation) -> Option<String> {
        (hook == Automation::Merged).then(|| "merge".to_owned())
    }

    fn category(&self, state: &str) -> Option<StatusCategory> {
        (state != "on_hold").then(|| TicketLifecycle::category(state)).flatten()
    }
}

fn desk() -> Application {
    common::bare_with(common::environment(&[]), common::provider().lifecycle(Desk))
        .refresh_database()
        .create()
}

#[laravel::test(app = desk)]
async fn a_host_lifecycle_replaces_the_shipped_one(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Swapped")
        .requester(r(&ada))
        .assignee(Some(r(&grace)))
        .as_system()
        .create()
        .await?;
    // The `assigned` automation is off: the ticket stays new.
    assert_eq!(ticket.status.as_deref(), Some("new"));
    let mut handle = tickets().for_ticket(&ticket).as_system();
    assert!(handle.allowed_transitions().await?.contains(&"escalate".to_owned()));
    handle.transition(TransitionData::new("escalate")).await?;
    assert_eq!(handle.ticket().status.as_deref(), Some("in_progress"));
    Ok(())
}

#[test]
fn a_lifecycle_is_checked_as_php_checks_it() {
    assert!(validate_lifecycle(&TicketLifecycle).is_ok());
    assert!(validate_lifecycle(&Desk).is_ok());
    let refused = validate_lifecycle(&Broken).map_err(|error| error.to_string());
    let message = refused.err().unwrap_or_default();
    assert!(message.contains("merge") || message.contains("on_hold"), "{message}");
}
