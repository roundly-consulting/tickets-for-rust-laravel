//! How the API is mounted: prefix and guest switch from the application's settings, stateless
//! guest routes, link-bound attachment URLs and per-user throttles (wave 6b A6, A20, A21, A22).

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

use laravel::auth::RequestGuard;
use laravel::http::Request;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use media_library_for_rust_laravel::data::AddMedia;
use serde_json::{Value, json};
use tickets_for_rust_laravel::data::GuestData;
use tickets_for_rust_laravel::{Ticket, TicketsServiceProvider, tickets};

use common::User;

fn moved() -> Application {
    common::configure_with(&[
        ("TICKETS_ROUTES", "on"),
        ("TICKETS_ROUTES_PREFIX", "helpdesk"),
        ("TICKETS_GUESTS", "off"),
    ])
    .create()
}

fn routed() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")]).create()
}

/// Signs requests in by an `x-user` header (an API-token stand-in).
struct HeaderGuard;

impl RequestGuard for HeaderGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(id) = request.header("x-user").and_then(|id| id.parse::<i64>().ok()) else {
            return Ok(None);
        };
        User::query().find(id).await
    }
}

fn tokens() -> Application {
    let provider = TicketsServiceProvider::new()
        .api_via::<User, HeaderGuard>()
        .requester::<User>("user")
        .assignable::<User>("user");
    common::bare_with(
        common::environment(&[("TICKETS_ROUTES", "on"), ("TICKETS_ROUTES_RATE_LIMIT", "2")]),
        provider,
    )
    .refresh_database()
    .with_services(|app| {
        app.instance(HeaderGuard);
    })
    .create()
}

async fn guest_ticket() -> laravel::Result<(Ticket, String)> {
    let ticket = tickets()
        .make()
        .subject("Cannot log in")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .attach([AddMedia::from_bytes(b"screenshot".to_vec(), "screen.txt")])
        .as_system()
        .create()
        .await?;
    let url = tickets().for_ticket(&ticket).guest_link(None).await?;
    let path = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
    let path = path[path.find('/').unwrap_or_default()..].to_owned();
    Ok((ticket, path))
}

fn expires(url: &str) -> i64 {
    url.split(['?', '&'])
        .find_map(|pair| pair.strip_prefix("expires="))
        .and_then(|value| value.parse().ok())
        .unwrap_or_default()
}

// A6: `TICKETS_ROUTES_PREFIX` and `TICKETS_GUESTS` were read before the app's settings existed.
#[laravel::test(app = moved)]
async fn the_prefix_and_the_guest_switch_come_from_the_settings(app: Application) -> laravel::Result<()> {
    let status = |uri: &'static str| {
        let app = &app;
        async move {
            app.get(uri)
                .header("accept", "application/json")
                .await
                .status()
                .as_u16()
        }
    };
    assert_eq!(status("/helpdesk/tickets").await, 401);
    assert_eq!(status("/api/tickets").await, 404);
    assert_eq!(status("/api/tickets/guest/TCK-1").await, 404);
    assert_eq!(status("/helpdesk/tickets/guest/TCK-1").await, 404);
    Ok(())
}

// A21: in session mode the guest routes sat in the `web` group, behind CSRF.
#[laravel::test(app = routed)]
async fn a_guest_replies_from_another_origin(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let (_, path) = guest_ticket().await?;
    let body: Value = serde_json::from_str(&app.get(&path).header("accept", "application/json").await.text())?;
    let reply = body["links"]["reply"].as_str().unwrap_or_default().to_owned();
    let reply = &reply[reply.find("/api").unwrap_or_default()..];
    let response = app
        .post(reply)
        .header("accept", "application/json")
        .header("sec-fetch-site", "cross-site")
        .header("origin", "https://support.example.test")
        .json(json!({"body": "Still broken."}))
        .await;
    assert_eq!(response.status().as_u16(), 201, "{}", response.text());
    Ok(())
}

// A20: guest attachment URLs were signed with a fresh TTL instead of the link's own expiry.
#[laravel::test(app = routed)]
async fn guest_attachment_urls_expire_with_the_link(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let start: Timestamp = "2026-12-05T10:00:00Z".parse()?;
    app.travel_to(start);
    let (_, path) = guest_ticket().await?;
    let link_expires = expires(&path);
    app.travel_to(start + SignedDuration::from_hours(48));
    let body: Value = serde_json::from_str(&app.get(&path).header("accept", "application/json").await.text())?;
    let attachments = body["data"]["attachments"].as_array().cloned().unwrap_or_default();
    assert_eq!(attachments.len(), 1, "{body}");
    let url = attachments[0]["url"].as_str().unwrap_or_default();
    assert_eq!(expires(url), link_expires, "{url}");
    for url in body["links"]["attachments"]
        .as_object()
        .into_iter()
        .flat_map(|links| links.values())
    {
        assert_eq!(expires(url.as_str().unwrap_or_default()), link_expires);
    }
    Ok(())
}

// A22: with a request guard the API throttle ran before authentication, so every client behind
// one IP shared one budget.
#[laravel::test(app = tokens)]
async fn the_api_throttle_counts_each_user(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let bob = common::user("Bob", false).await?;
    let status = |user: &User| {
        let app = &app;
        let id = user.id.to_string();
        async move {
            let response = app
                .get("/api/tickets")
                .header("accept", "application/json")
                .header("x-user", id)
                .await;
            response.status().as_u16()
        }
    };
    assert_eq!(status(&ada).await, 200);
    assert_eq!(status(&ada).await, 200);
    assert_eq!(status(&ada).await, 429);
    assert_eq!(status(&bob).await, 200);
    Ok(())
}
