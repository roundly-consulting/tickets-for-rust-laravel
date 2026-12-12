//! A host lifecycle with its own state names: every status read goes through it (the PHP
//! `tickets.lifecycle` swap casts `status` to the host's state enum). The lifecycle is one per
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
use tickets_for_rust_laravel::data::{ReplyData, TransitionData};
use tickets_for_rust_laravel::enums::{Automation, StatusCategory};
use tickets_for_rust_laravel::models::Ticket;
use tickets_for_rust_laravel::{TicketLifecycleDefinition, TicketState, TicketsError, resources, tickets};

use common::r;

/// A desk whose states are all its own.
#[derive(Debug, Clone, Copy)]
struct Desk;

impl Definition for Desk {
    fn name(&self) -> String {
        "DeskLifecycle".to_owned()
    }

    fn define(&self, lifecycle: &mut LifecycleBuilder) {
        lifecycle
            .states(["received", "working", "parked", "answered", "archived"])
            .initial("received")
            .terminal(["archived"]);
        lifecycle.state("parked").label("Parked by the desk");
        lifecycle
            .transition("work")
            .from(["received"])
            .to("working")
            .allow_system();
        lifecycle
            .transition("park")
            .from(["received", "working"])
            .to("parked")
            .allow_system();
        lifecycle
            .transition("unpark")
            .from(["parked"])
            .to("received")
            .allow_system();
        lifecycle
            .transition("answer")
            .from(["received", "working", "parked"])
            .to("answered")
            .allow_system();
        lifecycle
            .transition("again")
            .from(["answered"])
            .to("received")
            .allow_system();
        lifecycle
            .transition("archive")
            .from(["answered"])
            .to("archived")
            .allow_system();
        lifecycle
            .transition("drop")
            .from(["received", "working", "parked", "answered"])
            .to("archived")
            .requires_reason()
            .allow_system();
    }
}

impl TicketLifecycleDefinition for Desk {
    fn automation(&self, hook: Automation) -> Option<String> {
        Some(
            match hook {
                Automation::Assigned => return None,
                Automation::RequesterReplied => "unpark",
                Automation::RequesterReopened => "again",
                Automation::AutoClose => "archive",
                Automation::Merged => "drop",
            }
            .to_owned(),
        )
    }

    fn category(&self, state: &str) -> Option<StatusCategory> {
        Some(match state {
            "received" => StatusCategory::Open,
            "working" => StatusCategory::Active,
            "parked" => StatusCategory::Waiting,
            "answered" => StatusCategory::Resolved,
            "archived" => StatusCategory::Closed,
            _ => return None,
        })
    }

    fn color(&self, state: &str) -> Option<String> {
        (state == "parked").then(|| "amber".to_owned())
    }
}

fn desk() -> Application {
    common::bare_with(common::environment(&[]), common::provider().lifecycle(Desk))
        .refresh_database()
        .create()
}

async fn ticket(subject: &str, requester: &common::User) -> laravel::Result<Ticket> {
    Ok(tickets()
        .make()
        .subject(subject)
        .requester(r(requester))
        .as_system()
        .create()
        .await?)
}

#[laravel::test(app = desk)]
async fn the_model_reads_the_host_states(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let ticket = ticket("Received", &ada).await?;
    let state = ticket.state().ok_or_else(|| laravel::Error::msg("no state"))?;
    assert_eq!(state.value(), "received");
    assert_eq!(state.category(), StatusCategory::Open);
    assert!(state.status().is_none(), "not a shipped status");
    assert_eq!(ticket.status_category(), Some(StatusCategory::Open));
    assert!(ticket.is_unresolved());

    let mut handle = tickets().for_ticket(&ticket).as_system();
    assert_eq!(handle.status().await?.value(), "received");
    handle.transition(TransitionData::new("answer")).await?;
    let status = handle.status().await?;
    assert_eq!(status.category(), StatusCategory::Resolved);
    assert_eq!(status.to_string(), "answered");
    assert!(handle.ticket().is_resolved());
    assert!(!handle.ticket().is_unresolved());
    handle.transition(TransitionData::new("archive")).await?;
    assert!(handle.ticket().is_closed());
    assert_eq!(handle.status().await?.category(), StatusCategory::Closed);
    Ok(())
}

#[laravel::test(app = desk)]
async fn a_closed_host_state_refuses_replies_and_merges(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let closed = ticket("Archived", &ada).await?;
    let mut handle = tickets().for_ticket(&closed).as_system();
    handle.transition(TransitionData::new("drop").reason("Spam.")).await?;
    let closed = handle.ticket().clone();

    let mut requester = tickets().for_ticket(&closed).by(Some(r(&ada)));
    let reply = requester.reply(ReplyData::new("Hello?"), None).await;
    assert!(
        matches!(
            reply,
            Err(TicketsError::Closed { .. } | TicketsError::CommentsLocked(_))
        ),
        "{reply:?}"
    );

    let open = ticket("Open", &ada).await?;
    let mut source = tickets().for_ticket(&open).by(Some(r(&grace)));
    let merge = source.merge_into(&closed, None).await;
    assert!(matches!(merge, Err(TicketsError::InvalidMerge { .. })), "{merge:?}");
    Ok(())
}

#[laravel::test(app = desk)]
async fn a_requester_reply_runs_the_host_automation(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let ticket = ticket("Parked", &ada).await?;
    let mut desk = tickets().for_ticket(&ticket).as_system();
    desk.transition(TransitionData::new("park")).await?;
    let parked = desk.ticket().clone();
    assert_eq!(parked.status_category(), Some(StatusCategory::Waiting));

    let mut requester = tickets().for_ticket(&parked).by(Some(r(&ada)));
    requester.reply(ReplyData::new("Here it is."), None).await?;
    let after = Ticket::query().find(parked.id).await?;
    assert_eq!(after.and_then(|ticket| ticket.status), Some("received".to_owned()));
    Ok(())
}

#[laravel::test(app = desk)]
#[allow(clippy::unused_async)] // the test macro needs an async fn
async fn the_resource_presents_a_host_state(app: Application) -> laravel::Result<()> {
    let _ = app;
    let parked = resources::state(Some("parked"));
    assert_eq!(parked["value"], "parked");
    assert_eq!(parked["category"], "waiting");
    assert_eq!(parked["label"], "Parked by the desk");
    assert_eq!(parked["color"], "amber");
    let state = TicketState::of("archived").ok_or_else(|| laravel::Error::msg("no state"))?;
    assert_eq!(state.category(), StatusCategory::Closed);
    assert!(TicketState::of("new").is_none(), "the shipped states are gone");
    Ok(())
}
