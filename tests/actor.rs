//! The request's authenticated user as the actor of a call without `by()` (the PHP
//! `tickets.actor.from_auth` + `tickets.actor.guard`): the `ActorFromAuth` middleware and
//! `TICKETS_ACTOR_FROM_AUTH`.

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

use common::{User, r};
use laravel::http::Request;
use laravel::testing::prelude::*;
use tickets_for_rust_laravel::{ActorFromAuth, tickets};

fn configure(from_auth: &str) -> laravel::foundation::ApplicationBuilder {
    common::configure_with(&[("TICKETS_ACTOR_FROM_AUTH", from_auth)]).with_routing(|routing, _| {
        routing.web(|route| {
            route
                .post("/host/{reference}/watch", watch)
                .middleware(ActorFromAuth::<User>::new());
            route.post("/unwired/{reference}/watch", watch);
        });
    })
}

fn app() -> Application {
    configure("on").create()
}

fn app_without_auth_actor() -> Application {
    configure("off").create()
}

/// The acting user starts watching: only possible when the call has an actor.
async fn watch(request: Request) -> laravel::Result<String> {
    let reference = request.route("reference").unwrap_or_default().to_owned();
    let handle = tickets().for_reference(&reference).await?;
    Ok(match handle.watchers().watch().await {
        Ok(_) => "watching".to_owned(),
        Err(error) => error.to_string(),
    })
}

async fn ticket() -> laravel::Result<(User, String)> {
    let ada = common::user("Ada", false).await?;
    let ticket = tickets()
        .make()
        .subject("Printer jam")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    Ok((ada, ticket.reference))
}

#[laravel::test(app = app)]
async fn the_signed_in_user_acts_through_the_middleware(app: Application) -> laravel::Result<()> {
    let (_, reference) = ticket().await?;
    let grace = common::user("Grace", true).await?;
    let response = app.post(format!("/host/{reference}/watch")).acting_as(&grace).await;
    assert_eq!(response.text(), "watching");
    let watchers = tickets().for_reference(&reference).await?.watchers().all().await?;
    assert!(
        watchers.iter().any(|watcher| watcher.watcher() == r(&grace)),
        "{watchers:?}"
    );

    // Without the middleware, or as a guest, the call has no actor.
    let response = app.post(format!("/unwired/{reference}/watch")).acting_as(&grace).await;
    assert_ne!(response.text(), "watching");
    let response = app.post(format!("/host/{reference}/watch")).await;
    assert_ne!(response.text(), "watching");
    Ok(())
}

#[laravel::test(app = app_without_auth_actor)]
async fn the_switch_turns_it_off(app: Application) -> laravel::Result<()> {
    let (_, reference) = ticket().await?;
    let grace = common::user("Grace", true).await?;
    let response = app.post(format!("/host/{reference}/watch")).acting_as(&grace).await;
    assert_ne!(response.text(), "watching");
    Ok(())
}
