//! Wave 6b dual-review fixes: request-driven work stays bounded and scoped.

#![allow(clippy::too_many_lines)]

mod common;

use std::time::{Duration, Instant};

use laravel::testing::prelude::*;
use query_builder_for_rust_laravel::{QueryBuilderConfig, UnknownParameterMode};
use serde_json::{Value, json};
use tickets_for_rust_laravel::index;
use tickets_for_rust_laravel::resources::Viewer;
use tickets_for_rust_laravel::{Ticket, tickets};

use common::{User, r};

fn create() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")]).create()
}

fn ignoring_unknown_filters() -> Application {
    common::configure_with(&[])
        .with_config(|config, _| {
            config.section_mut::<QueryBuilderConfig>().unknown_filter = UnknownParameterMode::Ignore;
        })
        .create()
}

async fn call(app: &Application, user: Option<&User>, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let request = match method {
        "GET" => app.get(uri),
        _ => app.post(uri),
    }
    .header("accept", "application/json");
    let request = if body.is_null() { request } else { request.json(body) };
    let response = match user {
        Some(user) => request.acting_as(user).await,
        None => request.await,
    };
    let status = response.status().as_u16();
    (status, serde_json::from_str(&response.text()).unwrap_or(Value::Null))
}

// A1/B1: the guest route parses the query before the signature check; a 8,000-level key used to
// overflow the worker's stack and abort the process.
#[laravel::test(app = create)]
async fn a_deeply_nested_query_is_refused_not_fatal(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let ticket = tickets()
        .make()
        .subject("Deep")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let uri = format!(
        "/api/tickets/guest/{}?guest=1&v=1&expires=1&a{}=1",
        ticket.reference,
        "%5Bx%5D".repeat(8_000)
    );
    let (status, _) = call(&app, None, "GET", &uri, Value::Null).await;
    assert_eq!(status, 403);
    let (status, _) = call(
        &app,
        Some(&ada),
        "GET",
        &format!("/api/tickets?a{}=1", "%5B".repeat(20_000)),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    Ok(())
}

// A2/B11: `distinct` was quadratic and ran after the list had already failed `max`.
#[laravel::test(app = create)]
async fn an_oversized_bulk_list_is_refused_quickly(app: Application) -> laravel::Result<()> {
    let grace = common::user("Grace", true).await?;
    let references: Vec<String> = (0..100_000).map(|index| format!("T-{index}")).collect();
    let started = Instant::now();
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets/bulk",
        json!({"action": "unassign", "tickets": references}),
    )
    .await;
    assert_eq!(status, 422);
    assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
    assert!(body["errors"]["tickets"].is_array(), "{body}");
    assert!(
        body["errors"].get("tickets.0").is_none(),
        "item rules ran after max failed"
    );

    // Under the limit `distinct` still flags each duplicate.
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets/bulk",
        json!({"action": "unassign", "tickets": ["T-1", "T-2", "T-1"]}),
    )
    .await;
    assert_eq!(status, 422);
    assert!(
        body["errors"]["tickets.0"].is_array() && body["errors"]["tickets.2"].is_array(),
        "{body}"
    );
    assert!(body["errors"].get("tickets.1").is_none(), "{body}");
    Ok(())
}

// B2: in query-builder's `ignore` mode an unknown filter returned the unscoped query.
#[laravel::test(app = ignoring_unknown_filters)]
async fn an_ignored_unknown_filter_keeps_the_list_scoped(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let bob = common::user("Bob", false).await?;
    for (subject, requester) in [("Ada's", &ada), ("Bob's", &bob)] {
        tickets()
            .make()
            .subject(subject)
            .requester(r(requester))
            .as_system()
            .create()
            .await?;
    }
    let viewer = Viewer::user(r(&ada)).await;
    let subjects = |list: Vec<Ticket>| list.into_iter().map(|ticket| ticket.subject).collect::<Vec<_>>();
    let plain = subjects(Box::pin(index::tickets("", &viewer, false)).await?.get().await?);
    let unknown = subjects(
        Box::pin(index::tickets("filter[x]=1", &viewer, false))
            .await?
            .get()
            .await?,
    );
    assert_eq!(plain, ["Ada's"]);
    assert_eq!(unknown, plain);
    Ok(())
}
