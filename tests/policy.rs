//! The API's rules (the PHP `TicketPolicy`): host code asks them through `tickets().policy()`,
//! and a bound `TicketPolicy` replaces them in the API (the PHP policy class swap).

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

use std::sync::Arc;

use common::{User, r};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tickets_for_rust_laravel::data::ReplyData;
use tickets_for_rust_laravel::resources::Viewer;
use tickets_for_rust_laravel::{Ticket, TicketPolicy, TicketsError, async_trait, tickets};

async fn seed() -> laravel::Result<(User, User, User, Ticket)> {
    let ada = common::user("Ada", false).await?;
    let bob = common::user("Bob", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Printer jam")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    Ok((ada, bob, grace, ticket))
}

#[laravel::test(app = common::create)]
async fn hosts_ask_the_api_rules(_app: Application) -> laravel::Result<()> {
    let (ada, bob, grace, ticket) = seed().await?;
    let policy = tickets().policy().await?;
    let (ada_v, bob_v, grace_v) = (
        Viewer::user(r(&ada)).await,
        Viewer::user(r(&bob)).await,
        Viewer::user(r(&grace)).await,
    );

    assert!(policy.view_any(&bob_v).await.is_ok());
    assert!(policy.view(&ada_v, &ticket).await.is_ok());
    assert!(policy.view(&grace_v, &ticket).await.is_ok());
    // A stranger is told the ticket does not exist.
    assert!(matches!(
        policy.view(&bob_v, &ticket).await,
        Err(TicketsError::TicketNotFound { .. })
    ));
    assert!(policy.create(&bob_v).await.is_ok());
    assert!(policy.update(&ada_v, &ticket, &["subject"]).await.is_ok());
    assert!(policy.update(&ada_v, &ticket, &["priority"]).await.is_err());
    assert!(policy.update(&grace_v, &ticket, &["priority"]).await.is_ok());
    let ada_ref = r(&ada);
    for agent_only in [
        policy.note(&ada_v, &ticket).await,
        policy.view_internal(&ada_v, &ticket).await,
        policy.tag(&ada_v, &ticket).await,
        policy.link(&ada_v, &ticket).await,
        policy.delete(&ada_v, &ticket).await,
        policy.restore(&ada_v, &ticket).await,
        policy.merge(&ada_v, &ticket).await,
        policy.unassign(&ada_v, &ticket).await,
        policy.assign(&ada_v, &ticket, Some(&ada_ref)).await,
        policy.manage_categories(&ada_v).await,
        policy.manage_fields(&ada_v).await,
        policy.manage_tags(&ada_v).await,
        policy.view_tags(&ada_v).await,
    ] {
        assert!(matches!(agent_only, Err(TicketsError::Forbidden)), "{agent_only:?}");
    }
    for agent in [
        policy.note(&grace_v, &ticket).await,
        policy.merge(&grace_v, &ticket).await,
        policy.assign(&grace_v, &ticket, Some(&ada_ref)).await,
        policy.manage_tags(&grace_v).await,
        policy.view_tags(&grace_v).await,
    ] {
        assert!(agent.is_ok(), "{agent:?}");
    }
    assert!(policy.transition(&grace_v, &ticket, Some("start")).await.is_ok());
    assert!(policy.manage_watchers(&ada_v, &ticket, Some(&ada_ref)).await.is_ok());
    assert!(policy.manage_watchers(&ada_v, &ticket, Some(&r(&bob))).await.is_err());

    let reply = tickets()
        .for_ticket(&ticket)
        .by(Some(ada_ref.clone()))
        .reply(ReplyData::new("Still jammed."), None)
        .await?;
    assert!(policy.update_comment(&ada_v, &ticket, &reply).await.is_ok());
    assert!(policy.delete_comment(&bob_v, &ticket, &reply).await.is_err());
    assert!(policy.reply(&ada_v, &ticket).await.is_ok());
    tickets().for_ticket(&ticket).as_system().dismiss("Spam").await?;
    let closed = tickets().find_or_fail(&ticket.reference, false).await?;
    assert!(matches!(
        policy.reply(&ada_v, &closed).await,
        Err(TicketsError::Closed { .. })
    ));
    Ok(())
}

// Outside a running application the policy is an error, not a panic.
#[tokio::test]
async fn the_policy_outside_an_app_is_an_error() {
    assert!(tickets().policy().await.is_err());
}

/// No one may delete tickets, and agents may not see the transitions list's `start`.
struct Strict;

#[async_trait]
impl TicketPolicy for Strict {
    async fn delete(&self, _viewer: &Viewer, _ticket: &Ticket) -> Result<(), TicketsError> {
        Err(TicketsError::Forbidden)
    }

    async fn transition(&self, viewer: &Viewer, ticket: &Ticket, transition: Option<&str>) -> Result<(), TicketsError> {
        if transition == Some("start") {
            return Err(TicketsError::Forbidden);
        }
        tickets_for_rust_laravel::DefaultTicketPolicy
            .transition(viewer, ticket, transition)
            .await
    }
}

fn strict() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")])
        .with_services(|app| {
            app.instance_as(Arc::new(Strict) as Arc<dyn TicketPolicy>);
        })
        .create()
}

#[laravel::test(app = strict)]
async fn a_bound_policy_replaces_the_api_rules(app: Application) -> laravel::Result<()> {
    let (_, _, grace, ticket) = seed().await?;
    let path = format!("/api/tickets/{}", ticket.reference);
    let response = app
        .get(format!("{path}/transitions"))
        .header("accept", "application/json")
        .acting_as(&grace)
        .await;
    assert_eq!(response.status().as_u16(), 200);
    let body: Value = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    let names: Vec<&str> = body["data"].as_array().map_or_else(Vec::new, |rows| {
        rows.iter().filter_map(|row| row["name"].as_str()).collect()
    });
    assert!(!names.is_empty() && !names.contains(&"start"), "{body}");

    let response = app
        .post(format!("{path}/transitions/start"))
        .header("accept", "application/json")
        .json(json!({}))
        .acting_as(&grace)
        .await;
    assert_eq!(response.status().as_u16(), 403);

    let response = app
        .delete(&path)
        .header("accept", "application/json")
        .acting_as(&grace)
        .await;
    assert_eq!(response.status().as_u16(), 403);
    // The rest is the shipped policy.
    let response = app
        .get(&path)
        .header("accept", "application/json")
        .acting_as(&grace)
        .await;
    assert_eq!(response.status().as_u16(), 200);
    Ok(())
}
