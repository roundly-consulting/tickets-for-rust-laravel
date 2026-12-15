//! The JSON API (the PHP twin's `tests/Http`): tickets, the conversation, assignment, watchers,
//! tags, links, merge, fields, admin lists, bulk, guests, errors and no class names.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::too_many_lines)]

mod common;

use laravel::testing::prelude::*;
use media_library_for_rust_laravel::data::AddMedia;
use serde_json::{Value, json};
use tickets_for_rust_laravel::data::GuestData;
use tickets_for_rust_laravel::tickets;

use common::{User, r};

fn create() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")]).create()
}

async fn call(app: &Application, user: Option<&User>, method: &str, uri: &str, body: Value) -> (u16, Value) {
    let request = match method {
        "GET" => app.get(uri),
        "POST" => app.post(uri),
        "PUT" => app.put(uri),
        "PATCH" => app.patch(uri),
        _ => app.delete(uri),
    }
    .header("accept", "application/json");
    let request = if body.is_null() { request } else { request.json(body) };
    let response = match user {
        Some(user) => request.acting_as(user).await,
        None => request.await,
    };
    let status = response.status().as_u16();
    let text = response.text();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn no_class_names(body: &Value) {
    let text = body.to_string();
    assert!(
        !text.contains("::") && !text.contains("\\\\"),
        "class name over the wire: {text}"
    );
}

#[laravel::test(app = create)]
async fn tickets_are_opened_shown_updated_and_listed(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;

    let (status, body) = call(&app, None, "GET", "/api/tickets", Value::Null).await;
    assert_eq!(status, 401);
    assert!(body.is_object() || body.is_null());

    let (status, body) = call(&app, Some(&ada), "POST", "/api/tickets", json!({"subject": ""})).await;
    assert_eq!(status, 422);
    assert_eq!(body["errors"]["subject"][0], "The subject field is required.");

    let (status, body) = call(
        &app,
        Some(&ada),
        "POST",
        "/api/tickets",
        json!({"subject": "Printer jammed", "assignee": {"type": "user", "id": grace.id}}),
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["code"], "forbidden");

    let (status, body) = call(
        &app,
        Some(&ada),
        "POST",
        "/api/tickets",
        json!({"subject": "Printer jammed", "description": "Paper jam.", "channel": "web"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let reference = body["data"]["reference"].as_str().unwrap_or_default().to_owned();
    assert_eq!(reference, "TCK-1");
    no_class_names(&body);

    let (status, body) = call(
        &app,
        Some(&ada),
        "GET",
        &format!("/api/tickets/{reference}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(body["data"]["subject"], "Printer jammed");

    let (status, body) = call(&app, Some(&ada), "GET", "/api/tickets/TCK-99", Value::Null).await;
    assert_eq!((status, body["code"].as_str()), (404, Some("ticket_not_found")));

    let (status, body) = call(
        &app,
        Some(&ada),
        "PATCH",
        &format!("/api/tickets/{reference}"),
        json!({"subject": "Printer on floor 3 jammed"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["subject"], "Printer on floor 3 jammed");

    let (status, _) = call(
        &app,
        Some(&ada),
        "PATCH",
        &format!("/api/tickets/{reference}"),
        json!({"priority": "urgent"}),
    )
    .await;
    assert_eq!(status, 403);

    let (status, body) = call(&app, Some(&grace), "GET", "/api/tickets?per_page=5", Value::Null).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"][0]["reference"], "TCK-1");
    assert_eq!(body["meta"]["total"], 1);
    assert_eq!(body["meta"]["per_page"], 5);

    let (status, body) = call(&app, Some(&grace), "GET", "/api/tickets?per_page=0", Value::Null).await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = call(&app, Some(&grace), "GET", "/api/tickets?filter[nope]=1", Value::Null).await;
    assert_eq!(status, 400, "{body}");

    let (status, _) = call(
        &app,
        Some(&ada),
        "DELETE",
        &format!("/api/tickets/{reference}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("/api/tickets/{reference}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("/api/tickets/{reference}/restore"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    Ok(())
}

#[laravel::test(app = create)]
// One walk through the routes, as the PHP feature test does.
#[allow(clippy::too_many_lines)]
async fn agents_work_the_ticket(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let cy = common::user("Cy", false).await?;
    let ticket = tickets()
        .make()
        .subject("Cannot log in")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let other = tickets()
        .make()
        .subject("Also broken")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let base = format!("/api/tickets/{}", ticket.reference);

    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/transitions"), Value::Null).await;
    assert_eq!(status, 200);
    let names: Vec<&str> = body["data"].as_array().map_or(Vec::new(), |list| {
        list.iter()
            .filter_map(|transition| transition["name"].as_str())
            .collect()
    });
    assert!(names.contains(&"start"), "{names:?}");

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/transitions/start"),
        json!({}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["status"]["value"], "in_progress");
    let (status, _) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/transitions/Bad"),
        json!({}),
    )
    .await;
    assert_eq!(status, 404);
    let (status, body) = call(
        &app,
        Some(&ada),
        "POST",
        &format!("{base}/transitions/resolve"),
        json!({}),
    )
    .await;
    assert_eq!((status, body["code"].as_str()), (403, Some("forbidden")));

    let (status, body) = call(
        &app,
        Some(&grace),
        "PUT",
        &format!("{base}/assignee"),
        json!({"claim": true}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(&app, Some(&grace), "DELETE", &format!("{base}/assignee"), Value::Null).await;
    assert_eq!(status, 200);
    let (status, body) = call(&app, Some(&grace), "PUT", &format!("{base}/assignee"), json!({})).await;
    assert_eq!(status, 422, "{body}");

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/replies"),
        json!({"body": "On it."}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/notes"),
        json!({"body": "Internal."}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let note = body["data"]["id"].as_i64().unwrap_or_default();
    let (status, _) = call(
        &app,
        Some(&ada),
        "POST",
        &format!("{base}/notes"),
        json!({"body": "Sneaky."}),
    )
    .await;
    assert_eq!(status, 403);
    let (status, body) = call(&app, Some(&ada), "GET", &format!("{base}/comments"), Value::Null).await;
    assert_eq!(status, 200);
    assert_eq!(body["data"].as_array().map(Vec::len), Some(1));
    let (status, _) = call(
        &app,
        Some(&ada),
        "GET",
        &format!("{base}/comments?internal=1"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 403);
    let (status, body) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("{base}/comments?internal=1"),
        Value::Null,
    )
    .await;
    assert_eq!((status, body["data"].as_array().map(Vec::len)), (200, Some(2)));
    let (status, body) = call(
        &app,
        Some(&grace),
        "PATCH",
        &format!("{base}/comments/{note}"),
        json!({"body": "Edited."}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&ada),
        "DELETE",
        &format!("{base}/comments/{note}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 404);
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("{base}/comments/{note}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/watchers"),
        json!({"watcher": {"type": "user", "id": cy.id}}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    no_class_names(&body);
    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/watchers"), Value::Null).await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("{base}/watchers/user:{}", cy.id),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);
    let (status, _) = call(&app, Some(&ada), "POST", &format!("{base}/watch"), Value::Null).await;
    assert_eq!(status, 204);
    let (status, _) = call(&app, Some(&ada), "DELETE", &format!("{base}/watch"), Value::Null).await;
    assert_eq!(status, 204);

    let (status, body) = call(
        &app,
        Some(&grace),
        "PUT",
        &format!("{base}/tags"),
        json!({"tags": ["login", "vpn"]}),
    )
    .await;
    assert_eq!(
        (status, body["data"].as_array().map(Vec::len)),
        (200, Some(2)),
        "{body}"
    );
    let (status, _) = call(&app, Some(&ada), "PUT", &format!("{base}/tags"), json!({"tags": []})).await;
    assert_eq!(status, 403);

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/links"),
        json!({"ticket": other.reference, "type": "blocks"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let link = body["data"][0]["id"].as_i64().unwrap_or_default();
    let (status, _) = call(&app, Some(&grace), "GET", &format!("{base}/links"), Value::Null).await;
    assert_eq!(status, 200);
    let (status, body) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("{base}/links/{link}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204, "{body}");
    let (status, body) = call(&app, Some(&grace), "DELETE", &format!("{base}/links/999"), Value::Null).await;
    assert_eq!((status, body["code"].as_str()), (404, Some("link_not_found")));

    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/fields"), Value::Null).await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "PUT",
        &format!("{base}/fields"),
        json!({"fields": {}}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/activity"), Value::Null).await;
    assert_eq!(status, 200);
    no_class_names(&body);
    let (status, _) = call(&app, Some(&grace), "GET", &format!("{base}/attachments"), Value::Null).await;
    assert_eq!(status, 200);
    let (status, body) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("{base}/attachments/0190a6e2-7c3b-7f00-8000-000000000001"),
        Value::Null,
    )
    .await;
    assert_eq!((status, body["code"].as_str()), (404, Some("attachment_not_found")));

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/merge"),
        json!({"target": other.reference}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["moved"]["comments"], 2);
    Ok(())
}

#[laravel::test(app = create)]
async fn bulk_reports_each_ticket(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("One")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets/bulk",
        json!({"action": "assign", "tickets": [ticket.reference]}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets/bulk",
        json!({"action": "priority", "tickets": [ticket.reference, "TCK-99"], "priority": "high"}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"][0]["ok"], true);
    assert_eq!(body["data"][1]["code"], "ticket_not_found");
    for payload in [
        json!({"action": "assign", "claim": true, "tickets": [ticket.reference]}),
        json!({"action": "unassign", "tickets": [ticket.reference]}),
        json!({"action": "transition", "transition": "start", "tickets": [ticket.reference]}),
        json!({"action": "tags", "tags": {"attach": ["vpn"], "detach": []}, "tickets": [ticket.reference]}),
    ] {
        let (status, body) = call(&app, Some(&grace), "POST", "/api/tickets/bulk", payload).await;
        assert_eq!((status, &body["data"][0]["ok"]), (200, &json!(true)), "{body}");
    }
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/tickets/bulk",
        json!({"action": "priority", "tickets": [ticket.reference], "priority": "nope"}),
    )
    .await;
    assert_eq!((status, body["data"][0]["status"].as_i64()), (200, Some(422)), "{body}");
    Ok(())
}

#[laravel::test(app = create)]
// One walk through the routes, as the PHP feature test does.
#[allow(clippy::too_many_lines)]
async fn admins_manage_categories_fields_and_tags(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;

    let (status, _) = call(
        &app,
        Some(&ada),
        "POST",
        "/api/ticket-categories",
        json!({"name": "Hardware"}),
    )
    .await;
    assert_eq!(status, 403);
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-categories",
        json!({"name": {"en": "Hardware", "sk": "Hardvér"}, "default_priority": "high"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let category = body["data"]["id"].as_i64().unwrap_or_default();
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-categories",
        json!({"name": {"EN": 1}}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "PATCH",
        &format!("/api/ticket-categories/{category}"),
        json!({"is_active": false}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&ada),
        "GET",
        &format!("/api/ticket-categories/{category}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 404);
    let (status, body) = call(&app, Some(&grace), "GET", "/api/ticket-categories", Value::Null).await;
    assert_eq!((status, body["data"].as_array().map(Vec::len)), (200, Some(1)));
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("/api/ticket-categories/{category}/move"),
        json!({"parent_id": null, "position": 2}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(&app, Some(&grace), "GET", "/api/ticket-categories/x1", Value::Null).await;
    assert_eq!(status, 404);

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-fields",
        json!({"key": "serial", "type": "text", "label": "Serial", "rules": ["min:3"]}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let field = body["data"]["id"].as_i64().unwrap_or_default();
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-fields",
        json!({"key": "kind", "type": "nope", "label": "Kind"}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "PATCH",
        &format!("/api/ticket-fields/{field}"),
        json!({"label": "Serial number", "requester_visible": false}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&ada),
        "GET",
        &format!("/api/ticket-fields/{field}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 404);
    let (status, body) = call(&app, Some(&grace), "GET", "/api/ticket-fields", Value::Null).await;
    assert_eq!((status, body["data"].as_array().map(Vec::len)), (200, Some(1)));
    let (status, body) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("/api/ticket-fields?category={category}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("/api/ticket-fields/{field}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("/api/ticket-categories/{category}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);

    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        "/api/ticket-tags",
        json!({"name": "VPN", "color": "#ff0000"}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let tag = body["data"]["id"].as_i64().unwrap_or_default();
    let (status, body) = call(
        &app,
        Some(&grace),
        "PATCH",
        &format!("/api/ticket-tags/{tag}"),
        json!({"color": null}),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(&app, Some(&ada), "GET", "/api/ticket-tags", Value::Null).await;
    assert_eq!(status, 403);
    let (status, body) = call(&app, Some(&grace), "GET", "/api/ticket-tags", Value::Null).await;
    assert_eq!((status, body["data"].as_array().map(Vec::len)), (200, Some(1)));
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("/api/ticket-tags/{tag}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204);
    let (status, body) = call(&app, Some(&grace), "DELETE", "/api/ticket-tags/999", Value::Null).await;
    assert_eq!((status, body["code"].as_str()), (404, Some("tag_not_found")));
    Ok(())
}

#[laravel::test(app = create)]
async fn guests_follow_their_signed_link(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let grace = common::user("Grace", true).await?;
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
    let path = &path[path.find('/').unwrap_or_default()..];

    let (status, body) = call(&app, None, "GET", path, Value::Null).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["reference"], ticket.reference);
    no_class_names(&body);
    let reply = body["links"]["reply"].as_str().unwrap_or_default().to_owned();
    let reply = &reply[reply.find("/api").unwrap_or_default()..];
    let (status, body) = call(&app, None, "POST", reply, json!({"body": "Still broken."})).await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(body["messages"].as_array().map(Vec::len), Some(1));

    // The signed download and a signed transition.
    let local = |url: &str| url[url.find("/api").unwrap_or_default()..].to_owned();
    let downloads = body["links"]["attachments"].as_object().cloned().unwrap_or_default();
    assert_eq!(downloads.len(), 1, "{body}");
    let download = local(downloads.values().next().and_then(Value::as_str).unwrap_or_default());
    let response = app.get(&download).await;
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(response.text(), "screenshot");
    let tampered = download.replacen("/attachments/", "/attachments/0", 1);
    assert_eq!(app.get(&tampered).await.status().as_u16(), 403);
    let unknown = format!(
        "/api/tickets/guest/{}/attachments/00000000-0000-0000-0000-000000000000?{}",
        ticket.reference,
        download.split_once('?').map_or("", |(_, query)| query)
    );
    assert_eq!(app.get(&unknown).await.status().as_u16(), 403);
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .resolve(Some("Password reset.".into()))
        .await?;
    let (status, body) = call(&app, None, "GET", path, Value::Null).await;
    assert_eq!(status, 200, "{body}");
    let transitions = body["links"]["transitions"].as_object().cloned().unwrap_or_default();
    let reopen = local(transitions.get("reopen").and_then(Value::as_str).unwrap_or_default());
    assert!(reopen.contains("/transitions/reopen?"), "{body}");
    let (status, body) = call(&app, None, "POST", &reopen, json!({"reason": "Still locked out."})).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["data"]["status"]["value"], "open", "{body}");
    let (status, body) = call(
        &app,
        None,
        "POST",
        &format!(
            "/api/tickets/guest/{}/transitions/close?guest=1&v=1&expires=1&signature=x",
            ticket.reference
        ),
        json!({}),
    )
    .await;
    assert_eq!(status, 403, "{body}");

    let (status, body) = call(
        &app,
        None,
        "GET",
        &format!("/api/tickets/guest/{}?guest=1&v=1&expires=1", ticket.reference),
        Value::Null,
    )
    .await;
    assert_eq!((status, body["code"].as_str()), (403, Some("guest_link_invalid")));

    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.revoke_guest_access().await?;
    let (status, _) = call(&app, None, "GET", path, Value::Null).await;
    assert_eq!(status, 403);
    Ok(())
}

#[laravel::test(app = create)]
async fn attachments_and_activity_go_through_the_api(app: Application) -> laravel::Result<()> {
    use laravel::http::client::Attachment;
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Screenshots")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let base = format!("/api/tickets/{}", ticket.reference);

    let response = app
        .post(format!("{base}/attachments"))
        .header("accept", "application/json")
        .attach("file", Attachment::from_data(b"first".to_vec(), "first.txt"))
        .acting_as(&grace)
        .await;
    assert_eq!(response.status().as_u16(), 201, "{}", response.text());
    let stored: Value = serde_json::from_str(&response.text()).unwrap_or(Value::Null);
    no_class_names(&stored);
    let uuid = stored["data"]["uuid"]
        .as_str()
        .or_else(|| stored["data"]["id"].as_str())
        .unwrap_or_default()
        .to_owned();
    assert!(!uuid.is_empty(), "{stored}");

    let empty = app
        .post(format!("{base}/attachments"))
        .header("accept", "application/json")
        .form([("note", "no file")])
        .acting_as(&grace)
        .await;
    assert_eq!(empty.status().as_u16(), 422, "{}", empty.text());

    let (status, body) = call(&app, Some(&ada), "GET", &format!("{base}/attachments"), Value::Null).await;
    assert_eq!(
        (status, body["data"].as_array().map(Vec::len)),
        (200, Some(1)),
        "{body}"
    );
    let (status, body) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("{base}/attachments/{uuid}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&grace),
        "GET",
        &format!("{base}/attachments/00000000-0000-0000-0000-000000000000"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 404);
    let (status, body) = call(&app, Some(&ada), "GET", &format!("{base}/activity"), Value::Null).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(
        body["data"].as_array().cloned().unwrap_or_default(),
        [] as [serde_json::Value; 0]
    );
    no_class_names(&body);
    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/activity"), Value::Null).await;
    assert_eq!(status, 200, "{body}");
    let (status, _) = call(
        &app,
        Some(&ada),
        "DELETE",
        &format!("{base}/attachments/{uuid}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 403);
    let (status, _) = call(
        &app,
        Some(&grace),
        "DELETE",
        &format!("{base}/attachments/{uuid}"),
        Value::Null,
    )
    .await;
    assert_eq!(status, 204, "requester refused, agent allowed");
    let (status, body) = call(&app, Some(&ada), "GET", &format!("{base}/attachments"), Value::Null).await;
    assert_eq!(
        (status, body["data"].as_array().map(Vec::len)),
        (200, Some(0)),
        "{body}"
    );

    // Several files on a reply; too many are refused.
    let mut reply = app
        .post(format!("{base}/replies"))
        .header("accept", "application/json")
        .form([("body", "Here are the logs.")])
        .acting_as(&grace);
    for index in 0..2 {
        reply = reply.attach(
            "attachments[]",
            Attachment::from_data(format!("log {index}").into_bytes(), format!("log{index}.txt")),
        );
    }
    let reply = reply.await;
    assert_eq!(reply.status().as_u16(), 201, "{}", reply.text());
    let mut flood = app
        .post(format!("{base}/replies"))
        .header("accept", "application/json")
        .form([("body", "Too many.")])
        .acting_as(&grace);
    for index in 0..11 {
        flood = flood.attach(
            "attachments[]",
            Attachment::from_data(b"x".to_vec(), format!("f{index}.txt")),
        );
    }
    assert_eq!(flood.await.status().as_u16(), 422);
    Ok(())
}

#[laravel::test(app = create)]
async fn invalid_input_names_each_field(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Validated")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let base = format!("/api/tickets/{}", ticket.reference);
    let long = "x".repeat(300);
    let cases: Vec<(&str, String, Value, &str)> = vec![
        ("POST", "/api/tickets".into(), json!({}), "subject"),
        ("POST", "/api/tickets".into(), json!({"subject": long}), "subject"),
        ("POST", "/api/tickets".into(), json!({"subject": 5}), "subject"),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "category_id": "abc"}),
            "category_id",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "category_id": 0}),
            "category_id",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "due_at": "someday"}),
            "due_at",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "due_at": "2001-01-01T00:00:00Z"}),
            "due_at",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "tags": "vpn"}),
            "tags",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "tags": [long]}),
            "tags.0",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "watchers": [{"type": "user"}]}),
            "watchers.0.id",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "watchers": [{"type": "user", "id": 1, "extra": 1}]}),
            "watchers.0",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "guest": {"name": "Gus"}, "requester": {"type": "user", "id": 1}}),
            "guest",
        ),
        (
            "POST",
            "/api/tickets".into(),
            json!({"subject": "x", "guest": {"name": ["a"]}}),
            "guest.name",
        ),
        ("PATCH", base.clone(), json!({"subject": ""}), "subject"),
        ("PATCH", base.clone(), json!({"priority": null}), "priority"),
        ("PATCH", base.clone(), json!({"requester": "user:1"}), "requester"),
        (
            "POST",
            "/api/tickets/bulk".into(),
            json!({"action": "fly", "tickets": []}),
            "action",
        ),
        (
            "POST",
            "/api/tickets/bulk".into(),
            json!({"action": "assign", "tickets": ["A", "A"]}),
            "tickets.0",
        ),
        (
            "POST",
            "/api/tickets/bulk".into(),
            json!({"action": "assign", "tickets": ["A"], "claim": "maybe"}),
            "claim",
        ),
        (
            "POST",
            "/api/tickets/bulk".into(),
            json!({"action": "tags", "tickets": ["A"]}),
            "tags",
        ),
        ("PUT", format!("{base}/assignee"), json!({"claim": "no"}), "claim"),
        ("POST", format!("{base}/replies"), json!({"body": ""}), "body"),
        (
            "POST",
            format!("{base}/transitions/start"),
            json!({"reason": 5}),
            "reason",
        ),
        ("GET", format!("{base}/comments?per_page=0"), Value::Null, "per_page"),
        (
            "GET",
            format!("{base}/comments?internal=maybe"),
            Value::Null,
            "internal",
        ),
        ("GET", "/api/tickets?page=abc".into(), Value::Null, "page"),
        ("PUT", format!("{base}/fields"), json!({}), "fields"),
        ("PUT", format!("{base}/tags"), json!({"tags": "vpn"}), "tags"),
        ("POST", format!("{base}/links"), json!({"type": "blocks"}), "ticket"),
        (
            "POST",
            format!("{base}/links"),
            json!({"ticket": "TCK-9", "type": "loves"}),
            "type",
        ),
        ("POST", format!("{base}/merge"), json!({}), "target"),
        ("POST", "/api/ticket-categories".into(), json!({"name": ""}), "name"),
        (
            "POST",
            "/api/ticket-categories".into(),
            json!({"name": "x", "position": -1}),
            "position",
        ),
        (
            "POST",
            "/api/ticket-categories".into(),
            json!({"name": "x", "is_active": "maybe"}),
            "is_active",
        ),
    ];
    let mut wrong = Vec::new();
    for (method, uri, body, field) in &cases {
        let (status, answer) = call(&app, Some(&grace), method, uri, body.clone()).await;
        let named = answer["errors"]
            .as_object()
            .is_some_and(|errors| errors.contains_key(*field));
        if status != 422 || !named {
            wrong.push(format!("{method} {uri} {body}: {status} {answer}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    Ok(())
}

// Chat review B: an upload that didn't parse (one file under `attachments`, no `[]`) was
// dropped and the reply answered 201; PHP answers 422.
#[laravel::test(app = create)]
async fn an_upload_that_does_not_parse_is_refused(app: Application) -> laravel::Result<()> {
    use laravel::http::client::Attachment;
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Uploads")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let base = format!("/api/tickets/{}", ticket.reference);
    let single = app
        .post(format!("{base}/replies"))
        .header("accept", "application/json")
        .form([("body", "One file.")])
        .attach("attachments", Attachment::from_data(b"log".to_vec(), "log.txt"))
        .acting_as(&grace)
        .await;
    let body: Value = serde_json::from_str(&single.text()).unwrap_or(Value::Null);
    assert_eq!(single.status().as_u16(), 422, "{body}");
    assert!(body["errors"]["attachments"].is_array(), "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/attachments"),
        json!({"file": "not a file"}),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert!(body["errors"]["file"].is_array(), "{body}");
    let (status, body) = call(
        &app,
        Some(&grace),
        "POST",
        &format!("{base}/replies"),
        json!({"body": "No files.", "attachments": null}),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = call(&app, Some(&grace), "GET", &format!("{base}/attachments"), Value::Null).await;
    assert_eq!(body["data"].as_array().map(Vec::len), Some(0), "{status} {body}");
    Ok(())
}
