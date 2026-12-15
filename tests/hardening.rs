//! Wave 6b dual-review fixes: request-driven work stays bounded and scoped.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::too_many_lines)]
#![recursion_limit = "256"]

mod common;

use std::time::{Duration, Instant};

use laravel::event::Event;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use query_builder_for_rust_laravel::{QueryBuilderConfig, UnknownParameterMode};
use serde_json::{Value, json};
use tickets_for_rust_laravel::data::{CategoryData, GuestData, TagData};
use tickets_for_rust_laravel::events::{TicketAssigned, TicketCreated, TicketMentioned};
use tickets_for_rust_laravel::index;
use tickets_for_rust_laravel::resources::Viewer;
use tickets_for_rust_laravel::{AgentScope, Ticket, TicketsConfig, TicketsError, tickets};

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
        "DELETE" => app.delete(uri),
        "PATCH" => app.patch(uri),
        "PUT" => app.put(uri),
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

/// Every agent works on every ticket, but through a condition (a restricted scope's code path).
struct EveryTicket;

#[package_toolkit_for_rust_laravel::async_trait]
impl AgentScope for EveryTicket {
    async fn allows(&self, _agent: &ModelRef, _ticket: &Ticket) -> bool {
        true
    }

    async fn constrain(&self, _agent: &ModelRef) -> Option<laravel::db::Condition> {
        Some(Ticket::id.gt(0_i64))
    }
}

fn scoped_agents() -> Application {
    common::configure_with(&[])
        .with_services(|app| {
            app.instance_as(std::sync::Arc::new(EveryTicket) as std::sync::Arc<dyn AgentScope>);
        })
        .create()
}

/// `count` bare ticket rows of `requester`, inserted in bulk (`trashed`: soft-deleted).
async fn many_tickets(requester: &User, count: i64, trashed: bool) -> laravel::Result<()> {
    let now = laravel::time::Timestamp::now();
    for start in (0..count).step_by(500) {
        let rows: Vec<laravel::db::Values> = (start..(start + 500).min(count))
            .map(|number| {
                laravel::db::Values::new()
                    .set("reference", format!("BULK-{number}"))
                    .set("number", number)
                    .set("sequence_scope", "bulk")
                    .set("subject", "Bulk")
                    .set("priority", "normal")
                    .set("requester_type", "user")
                    .set("requester_id", requester.id)
                    .set("channel", "api")
                    .set("guest_access_version", 1_i64)
                    .set("last_activity_at", now)
                    .set("created_at", now)
                    .set("updated_at", now)
                    .set("deleted_at", trashed.then_some(now))
            })
            .collect();
        laravel::db::table("tickets").insert(rows).await?;
    }
    Ok(())
}

// A12/B15: the restricted agent's default sort bound every ticket id of the scope, past the
// driver's bind limit (SQLite's 32,766 here; 65,535 on PostgreSQL and MySQL).
#[laravel::test(app = scoped_agents)]
async fn a_large_agent_scope_still_lists(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    many_tickets(&ada, 33_000, false).await?;
    let agent = Viewer::user(r(&grace)).await;
    let page = Box::pin(index::tickets("", &agent, false))
        .await?
        .limit(3)
        .get()
        .await?;
    assert_eq!(page.len(), 3);
    let page = Box::pin(index::tickets("sort=last_activity_at", &agent, false))
        .await?
        .limit(3)
        .get()
        .await?;
    assert_eq!(page.len(), 3);
    Ok(())
}

// B15: deleting a tag bound every tagged ticket's id.
#[laravel::test(app = common::create)]
async fn deleting_a_tag_on_many_tickets_binds_no_id_list(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    // Trashed, so the per-ticket untagging (a write each) stays out of the test's time.
    many_tickets(&ada, 33_000, true).await?;
    let tag = tickets()
        .tags()
        .create(TagData {
            name: "bulk".to_owned(),
            color: None,
            project: None,
        })
        .await?;
    // The rows' own keys: an id sequence that isn't reset between tests starts past 1.
    let ids: Vec<i64> = laravel::db::table("tickets").pluck("id").await?;
    let pivot: Vec<laravel::db::Values> = ids
        .into_iter()
        .map(|id| {
            laravel::db::Values::new()
                .set("ticket_id", id)
                .set("ticket_tag_id", tag.id)
        })
        .collect();
    for chunk in pivot.chunks(500) {
        laravel::db::table("ticket_tag").insert(chunk.to_vec()).await?;
    }
    tickets().tags().delete(&tag).await?;
    Ok(())
}

// A5/B5/B6: a duration past jiff's span range panicked; past the calendar it fell back to "now".
#[laravel::test(app = common::create)]
async fn out_of_range_durations_are_refused(app: Application) -> laravel::Result<()> {
    let _ = app;
    for due_in in ["P20000Y", "PT999999999999H", "P9000Y"] {
        let refused = tickets()
            .categories()
            .create(CategoryData {
                default_due_in: Some(due_in.to_owned()),
                ..CategoryData::new("Hardware")
            })
            .await;
        assert!(
            matches!(
                &refused,
                Err(TicketsError::InvalidCategory {
                    key_message: "category.invalid_due_in",
                    ..
                })
            ),
            "{due_in}: {refused:?}"
        );
    }
    let mut config = TicketsConfig::current();
    config.guest_link_ttl = "P20000Y".to_owned();
    assert!(config.validate().is_err());
    config.guest_link_ttl = "P9000Y".to_owned();
    assert!(config.validate().is_err());
    let mut config = TicketsConfig::current();
    config.attachments_max_kb = i64::MAX.to_string();
    assert!(config.validate().is_err());
    let mut config = TicketsConfig::current();
    config.app_timezone = "Mars/Olympus".to_owned();
    // The framework's own setting: named `app.timezone`, not under `tickets.`.
    let error = config
        .validate()
        .err()
        .map_or_else(String::new, |error| error.to_string());
    assert!(
        error.contains("app.timezone") && !error.contains("tickets.app"),
        "{error}"
    );
    Ok(())
}

// A7: the default watchable list missed `guest`, so the API refused guest watchers.
#[laravel::test(app = create)]
async fn agents_manage_guest_watchers(app: Application) -> laravel::Result<()> {
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Printer")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .as_system()
        .create()
        .await?;
    let guest = ticket.requester_id;
    let uri = format!("/api/tickets/{}/watchers/guest:{guest}", ticket.reference);
    let (status, body) = call(&app, Some(&grace), "DELETE", &uri, Value::Null).await;
    assert_eq!(status, 204, "{body}");
    let uri = format!("/api/tickets/{}/watchers", ticket.reference);
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &uri,
        json!({"watcher": {"type": "guest", "id": guest}}),
    )
    .await;
    assert!(matches!(status, 200 | 201), "{status} {body}");
    Ok(())
}

static ASSIGNED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn failing_and_chained_listeners() -> Application {
    common::configure_with(&[])
        .with_services(|app| {
            // A14: a host listener that fails after the commit.
            app.events()
                .listen(async |event: Event<TicketCreated>| -> laravel::Result<()> {
                    if event.ticket.subject == "Fail after commit" {
                        return Err(laravel::Error::msg("the CRM is down"));
                    }
                    Ok(())
                });
            // B7: an at-dispatch listener that runs another ticket action.
            app.events()
                .listen_at_dispatch(async |event: Event<TicketCreated>| -> laravel::Result<()> {
                    if event.ticket.subject == "Chain" {
                        assign_grace(event.ticket.clone()).await?;
                    }
                    Ok(())
                });
            app.events()
                .listen(async |event: Event<TicketAssigned>| -> laravel::Result<()> {
                    if let Ok(mut seen) = ASSIGNED.lock() {
                        seen.push(event.ticket.reference.clone());
                    }
                    Ok(())
                });
        })
        .create()
}

/// Assigns the ticket to Grace (boxed: the listener's future would otherwise name itself).
fn assign_grace(ticket: Ticket) -> std::pin::Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>> {
    Box::pin(async move {
        let grace = User::query()
            .filter(User::name.eq(Some("Grace".to_owned())))
            .first()
            .await?;
        if let Some(grace) = grace {
            tickets().for_ticket(&ticket).as_system().assign(r(&grace)).await?;
        }
        Ok(())
    })
}

// A14: a failing after-commit listener turned a committed ticket into an error, so a retry filed
// a second one.
#[laravel::test(app = failing_and_chained_listeners)]
async fn a_failing_after_commit_listener_keeps_the_ticket(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let created = tickets()
        .make()
        .subject("Fail after commit")
        .requester(r(&ada))
        .as_system()
        .create()
        .await;
    assert!(created.is_ok(), "{created:?}");
    assert_eq!(Ticket::query().count().await?, 1);
    Ok(())
}

// B7: events of an action run by an at-dispatch listener were staged after the outbox drained.
#[laravel::test(app = failing_and_chained_listeners)]
async fn events_of_a_chained_action_are_dispatched(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Chain")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let fresh = Ticket::query().find(ticket.id).await?.map(|ticket| ticket.assignee_id);
    assert!(matches!(fresh, Some(Some(_))), "the listener did not assign");
    let seen = ASSIGNED.lock().map_or_else(|_| Vec::new(), |seen| seen.clone());
    assert!(seen.contains(&ticket.reference), "{seen:?}");
    Ok(())
}

static MENTIONED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn mention_listening() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")])
        .with_services(|app| {
            app.events()
                .listen_at_dispatch(async |event: Event<TicketMentioned>| -> laravel::Result<()> {
                    if let Ok(mut seen) = MENTIONED.lock() {
                        seen.push(event.ticket.reference.clone());
                    }
                    Ok(())
                });
        })
        .create()
}

// A23/B9/B10/B14: soft-deleted guests, categories and tickets, and deleted host rows, were read
// as live.
#[laravel::test(app = mention_listening)]
async fn trashed_and_deleted_records_stay_hidden(app: Application) -> laravel::Result<()> {
    let grace = common::user("Grace", true).await?;
    let zoe = common::user("Zoe", true).await?;
    let ada = common::user("Ada", false).await?;
    let category = tickets().categories().create(CategoryData::new("Hardware")).await?;
    let ticket = tickets()
        .make()
        .subject("Printer")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .category(Some(category.id))
        .assignee(Some(r(&zoe)))
        .as_system()
        .create()
        .await?;
    let link = tickets().for_ticket(&ticket).guest_link(None).await?;
    let path = link.split_once("://").map_or(link.as_str(), |(_, rest)| rest);
    let path = path[path.find('/').unwrap_or_default()..].to_owned();
    let other = tickets()
        .make()
        .subject("Other")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    tickets()
        .for_ticket(&ticket)
        .as_system()
        .links()
        .add(&other, tickets_for_rust_laravel::enums::LinkType::RelatesTo)
        .await?;

    let now = laravel::time::Timestamp::now();
    laravel::db::table("ticket_guests")
        .filter(laravel::db::col("id").eq(ticket.requester_id))
        .update(laravel::db::Values::new().set("deleted_at", now))
        .await?;
    laravel::db::table("ticket_categories")
        .filter(laravel::db::col("id").eq(category.id))
        .update(laravel::db::Values::new().set("deleted_at", now))
        .await?;
    laravel::db::table("users")
        .filter(laravel::db::col("id").eq(zoe.id))
        .delete()
        .await?;
    tickets().for_ticket(&other).as_system().delete().await?;

    // B9: a trashed guest's link no longer opens the ticket.
    let (status, _) = call(&app, None, "GET", &path, Value::Null).await;
    assert_eq!(status, 403);
    // A23: the trashed category and the deleted assignee render as null, the trashed guest too.
    let (status, body) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("/api/tickets/{}", ticket.reference),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["category"], Value::Null, "{body}");
    assert_eq!(body["data"]["assignee"], Value::Null, "{body}");
    assert_eq!(body["data"]["requester"], Value::Null, "{body}");
    // B10: a link to a trashed ticket is not listed.
    let links = tickets().for_ticket(&ticket).links().all().await?;
    assert!(links.is_empty(), "{links:?}");

    // B14: a mention on a trashed ticket's message announces nothing (a live one's does).
    mention(ticket.id, grace.id).await?;
    mention(other.id, grace.id).await?;
    let seen = MENTIONED.lock().map_or_else(|_| Vec::new(), |seen| seen.clone());
    assert!(seen.contains(&ticket.reference), "{seen:?}");
    assert!(!seen.contains(&other.reference), "{seen:?}");
    Ok(())
}

/// Posts `@Grace` on the ticket straight through the comments tables, then announces it.
async fn mention(ticket: i64, user: i64) -> laravel::Result<()> {
    let now = laravel::time::Timestamp::now();
    let comment = laravel::db::table("comments")
        .insert_get_id(
            laravel::db::Values::new()
                .set("commentable_type", "ticket")
                .set("commentable_id", ticket)
                .set("comment", "Ping @Grace")
                .set("created_at", now)
                .set("updated_at", now),
            "id",
        )
        .await?;
    let id = laravel::db::table("comment_mentions")
        .insert_get_id(
            laravel::db::Values::new()
                .set("comment_id", comment)
                .set("handle", "Grace")
                .set("mentionable_type", "User")
                .set("mentionable_id", user)
                .set("created_at", now)
                .set("updated_at", now),
            "id",
        )
        .await?;
    if let Some(mention) = comments_for_rust_laravel::CommentMention::query().find(id).await? {
        laravel::event::dispatch(comments_for_rust_laravel::events::CommentMentioned { mention }).await?;
    }
    Ok(())
}

// B12/A26: validation or the other ticket's lookup ran before the caller's own access check, so
// a bad body or a named reference told a requester which tickets exist.
#[laravel::test(app = create)]
async fn statuses_do_not_tell_which_tickets_exist(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let bob = common::user("Bob", false).await?;
    let hidden = tickets()
        .make()
        .subject("Bob's")
        .requester(r(&bob))
        .as_system()
        .create()
        .await?;
    let own = tickets()
        .make()
        .subject("Ada's")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let bad = json!({"reason": [1], "payload": "x", "assignee": 5, "body": "", "per_page": 0,
        "fields": "x", "watcher": 5, "tags": "x", "ticket": "", "type": "nope", "target": ""});
    let cases = [
        ("POST", "transitions/close"),
        ("PUT", "assignee"),
        ("GET", "comments?per_page=0"),
        ("POST", "replies"),
        ("POST", "notes"),
        ("PATCH", "comments/1"),
        ("PUT", "fields"),
        ("POST", "watchers"),
        ("PUT", "tags"),
        ("POST", "links"),
        ("POST", "merge"),
    ];
    let mut wrong = Vec::new();
    for (method, path) in cases {
        let body = if method == "GET" { Value::Null } else { bad.clone() };
        let (missing, _) = call(
            &app,
            Some(&ada),
            method,
            &format!("/api/tickets/TCK-999/{path}"),
            body.clone(),
        )
        .await;
        let (invisible, _) = call(
            &app,
            Some(&ada),
            method,
            &format!("/api/tickets/{}/{path}", hidden.reference),
            body,
        )
        .await;
        if missing != invisible {
            wrong.push(format!("{method} {path}: missing {missing}, invisible {invisible}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    // A26: on her own ticket, a requester may not link or merge, whichever reference she names.
    for (path, key) in [("links", "ticket"), ("merge", "target")] {
        let uri = format!("/api/tickets/{}/{path}", own.reference);
        let mut answers = Vec::new();
        for named in ["TCK-999", hidden.reference.as_str()] {
            let (status, _) = call(
                &app,
                Some(&ada),
                "POST",
                &uri,
                json!({key: named, "type": "relates_to"}),
            )
            .await;
            answers.push(status);
        }
        assert_eq!(answers, [403, 403], "{path}");
    }
    Ok(())
}

// B8: rules the parser can't enforce (an unknown rule, a PCRE-only regex, a bad bound) were
// dropped silently, so a value they should refuse was stored.
#[laravel::test(app = create)]
async fn rules_that_cannot_be_enforced_are_refused(app: Application) -> laravel::Result<()> {
    let _ = app;
    for rules in [&["regex:/^(?=.*\\d).+$/"][..], &["max:abc"], &["min"], &["between:1"]] {
        let defined = tickets()
            .fields()
            .make("code", tickets_for_rust_laravel::enums::FieldType::Text)
            .rules(rules.iter().copied())
            .define()
            .await;
        assert!(defined.is_err(), "{rules:?}");
    }
    // A rule stored before (or written by hand) that can't be enforced refuses the value.
    let field = tickets()
        .fields()
        .make("serial", tickets_for_rust_laravel::enums::FieldType::Text)
        .define()
        .await?;
    let mut stored = field.clone();
    laravel::model::update!(stored {
        rules: Some(json!(["size:9"]))
    })
    .await?;
    let ada = common::user("Ada", false).await?;
    let ticket = tickets()
        .make()
        .subject("Serial")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let handle = tickets().for_ticket(&ticket).as_system();
    let refused = handle.fields().set("serial", json!("abc")).await.is_err();
    assert!(refused);
    // Settings that name rules the parser lacks fail at boot.
    let mut config = TicketsConfig::current();
    config.fields_allowed_rules = vec!["uuid".to_owned()];
    assert!(config.validate().is_err());
    let mut config = TicketsConfig::current();
    config.guest_fields[0] = config.guest_fields[0].clone().rules(["required", "size:9"]);
    assert!(config.validate().is_err());
    Ok(())
}

fn notification() -> tickets_for_rust_laravel::notifications::TicketNotification {
    tickets_for_rust_laravel::notifications::TicketNotification {
        kind: tickets_for_rust_laravel::enums::NotificationType::Created,
        recipient: ModelRef::new("guest", 1),
        email: Some("gus@example.test".to_owned()),
        subject: "[TCK-1] Printer (3rd floor) down!".to_owned(),
        greeting: "Hello Gus\\_Smith,".to_owned(),
        lines: vec!["Printer \\(3rd floor\\) down\\! \\\\o/".to_owned()],
        action: Some((
            "View ticket".to_owned(),
            "https://desk.example.test/tickets/guest/TCK-1?guest=1&signature=s3cr3t".to_owned(),
        )),
        payload: serde_json::Map::new(),
    }
}

// B16: the mail is plain text, but its lines carried the Markdown escapes.
#[test]
fn the_plain_text_mail_has_no_markdown_escapes() {
    let text = notification().text();
    assert!(text.contains("Hello Gus_Smith,"), "{text}");
    assert!(text.contains("Printer (3rd floor) down! \\o/"), "{text}");
}

// B20: Debug printed the signed guest link and the mail address.
#[test]
fn debug_output_hides_links_and_addresses() {
    let printed = format!("{:?}", notification());
    assert!(
        !printed.contains("s3cr3t") && !printed.contains("gus@example.test"),
        "{printed}"
    );
    let outcome = tickets_for_rust_laravel::Outcome::Url("https://x.test/?signature=s3cr3t".to_owned());
    assert!(!format!("{outcome:?}").contains("s3cr3t"));
}

// B17: field errors came out alphabetically, so `message` named another field than Laravel's.
#[laravel::test(app = create)]
async fn errors_keep_the_rule_order(app: Application) -> laravel::Result<()> {
    let grace = common::user("Grace", true).await?;
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets",
        json!({"subject": 5, "description": 5}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    let keys: Vec<&String> = body["errors"]
        .as_object()
        .map_or_else(Vec::new, |errors| errors.keys().collect());
    assert_eq!(keys.first().map(|key| key.as_str()), Some("subject"), "{body}");
    assert!(
        body["message"].as_str().unwrap_or_default().contains("subject"),
        "{body}"
    );
    Ok(())
}

// B19: a map key with a dot was split into a path, so `options: {"1.5": …}` failed as required.
#[laravel::test(app = create)]
async fn map_keys_may_hold_dots(app: Application) -> laravel::Result<()> {
    let grace = common::user("Grace", true).await?;
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-fields",
        json!({"key": "size", "type": "select", "label": "Size", "options": {"1.5": "One and a half", "2": "Two"}}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-fields",
        json!({"key": "width", "type": "select", "label": "Width", "options": {"1.5": [], "2": "Two"}}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert!(body["errors"].get("options.1.5").is_some(), "{body}");
    assert!(!body.to_string().contains("\\u0000"), "{body}");
    Ok(())
}

static RECORDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static QUERIES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

// B13: listing tickets loaded every comment row, bodies included, only to count them.
#[laravel::test(app = create)]
async fn the_list_counts_messages_without_loading_them(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Counted")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle
        .reply(tickets_for_rust_laravel::data::ReplyData::new("Public."), None)
        .await?;
    handle
        .note(tickets_for_rust_laravel::data::ReplyData::new("Internal."))
        .await?;
    laravel::db::listen(|query| {
        if RECORDING.load(std::sync::atomic::Ordering::SeqCst)
            && let Ok(mut queries) = QUERIES.lock()
        {
            queries.push(query.sql.clone());
        }
    });
    RECORDING.store(true, std::sync::atomic::Ordering::SeqCst);
    let (status, agent) = call(&app, Some(&grace), "GET", "/api/tickets", Value::Null).await;
    let (_, requester) = call(&app, Some(&ada), "GET", "/api/tickets", Value::Null).await;
    RECORDING.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(status, 200, "{agent}");
    assert_eq!(agent["data"][0]["messages_count"], json!(2), "{agent}");
    assert_eq!(requester["data"][0]["messages_count"], json!(1), "{requester}");
    let queries = QUERIES.lock().map_or_else(|_| Vec::new(), |queries| queries.clone());
    let loads: Vec<&String> = queries
        .iter()
        .filter(|sql| {
            let sql = sql.to_lowercase();
            (sql.contains("from \"comments\"") || sql.contains("from `comments`")) && !sql.contains("count(")
        })
        .collect();
    assert!(loads.is_empty(), "{loads:#?}");
    Ok(())
}

// B22: the lookup compared the full slug, the stored one is cut at 80, so a long name made a
// new `-2` tag on every attach.
#[laravel::test(app = create)]
async fn a_long_tag_name_finds_its_tag_again(app: Application) -> laravel::Result<()> {
    let _ = app;
    let ada = common::user("Ada", false).await?;
    let name = "щ".repeat(64);
    for subject in ["First", "Second"] {
        tickets()
            .make()
            .subject(subject)
            .requester(r(&ada))
            .tags([name.clone()])
            .as_system()
            .create()
            .await?;
    }
    assert_eq!(tickets_for_rust_laravel::TicketTag::query().count().await?, 1);
    Ok(())
}

// Chat review D: a project's own categories, fields and tags listed deleted rows.
#[laravel::test(app = common::create)]
async fn a_projects_relations_hide_deleted_rows(app: Application) -> laravel::Result<()> {
    use tickets_for_rust_laravel::TicketProject;
    let _ = app;
    let acme = common::project("Acme", "SUP").await?;
    let project = Some(ModelRef::of(&acme));
    let category = tickets()
        .categories()
        .make("Hardware")
        .project(project.clone())
        .create()
        .await?;
    let field = tickets()
        .fields()
        .make("serial", tickets_for_rust_laravel::enums::FieldType::Text)
        .project(project.clone())
        .define()
        .await?;
    let tag = tickets()
        .tags()
        .create(TagData {
            name: "vip".to_owned(),
            color: None,
            project: project.clone(),
        })
        .await?;
    assert_eq!(
        (
            acme.ticket_categories().count().await?,
            acme.ticket_fields().count().await?,
            acme.ticket_tags().count().await?
        ),
        (1, 1, 1)
    );
    tickets().categories().delete(&category, None).await?;
    tickets().fields().delete(&field).await?;
    tickets().tags().delete(&tag).await?;
    assert_eq!(
        (
            acme.ticket_categories().count().await?,
            acme.ticket_fields().count().await?,
            acme.ticket_tags().count().await?
        ),
        (0, 0, 0)
    );
    Ok(())
}

// Chat review C: a whole-day upper bound ended at 23:59:59, missing a row stored later in that
// second (Laravel Rust keeps sub-second timestamps); a new ticket's due date kept its fraction.
#[laravel::test(app = common::create)]
async fn a_whole_day_upper_bound_takes_the_last_second(app: Application) -> laravel::Result<()> {
    let late: laravel::time::Timestamp = "2026-01-05T23:59:59.600Z".parse()?;
    app.travel_to(late);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Late")
        .requester(r(&ada))
        .due(Some(late))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let stored = Ticket::query()
        .find(ticket.id)
        .await?
        .ok_or_else(|| laravel::abort_with(500, "missing"))?;
    assert_eq!(
        stored.due_at.map(laravel::time::Timestamp::subsec_nanosecond),
        Some(0),
        "due_at keeps whole seconds"
    );
    // Put the fraction back so the bound is what's tested.
    laravel::db::table("tickets")
        .filter(laravel::db::col("id").eq(ticket.id))
        .update(laravel::db::Values::new().set("due_at", late))
        .await?;
    let agent = Viewer::user(r(&grace)).await;
    for query in ["filter[created_to]=2026-01-05", "filter[due_to]=2026-01-05"] {
        let found = Box::pin(index::tickets(query, &agent, true)).await?.count().await?;
        assert_eq!(found, 1, "{query}");
    }
    let found = Box::pin(index::tickets("filter[created_to]=2026-01-04", &agent, true))
        .await?
        .count()
        .await?;
    assert_eq!(found, 0);
    Ok(())
}
