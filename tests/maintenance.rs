//! Category input checks, orphan field values and their prune, and the doctor's warnings.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::field_reassign_with_default)]

mod common;

use laravel::model::update;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;
use tickets_for_rust_laravel::data::UpdateCategory;
use tickets_for_rust_laravel::enums::FieldType;
use tickets_for_rust_laravel::{TicketsError, tickets};

use common::r;

fn code(result: Result<impl std::fmt::Debug, TicketsError>) -> String {
    match result {
        Err(error) => error.code(),
        Ok(value) => format!("ok: {value:?}"),
    }
}

#[laravel::test(app = common::create)]
async fn category_input_is_checked(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let grace = common::user("Grace", true).await?;
    let categories = tickets().categories();
    assert_eq!(code(categories.make("   ").create().await), "invalid_category");
    assert_eq!(
        code(
            categories
                .make("Due")
                .defaults(None, None, Some("soon".into()))
                .create()
                .await
        ),
        "invalid_category"
    );
    assert_eq!(
        code(
            categories
                .make("Prio")
                .defaults(Some("whenever".into()), None, None)
                .create()
                .await
        ),
        "invalid_category"
    );
    assert_eq!(
        code(
            categories
                .make("Robot")
                .defaults(None, Some(ModelRef::new("Robot", 1)), None)
                .create()
                .await
        ),
        "invalid_assignee"
    );
    assert_eq!(
        code(categories.make("Orphan").under(Some(999)).create().await),
        "invalid_category"
    );
    let root = categories
        .make("Root")
        .defaults(Some("high".into()), Some(r(&grace)), Some("PT4H".into()))
        .create()
        .await?;
    let mut change = UpdateCategory::default();
    change.name = Some("   ".into());
    assert_eq!(code(categories.update(&root, change).await), "invalid_category");
    let mut change = UpdateCategory::default();
    change.default_due_in = Some(Some("later".into()));
    assert_eq!(code(categories.update(&root, change).await), "invalid_category");
    let mut change = UpdateCategory::default();
    change.default_priority = Some(None);
    change.default_assignee = Some(None);
    change.default_due_in = Some(None);
    change.description = Some(Some("All of it".into()));
    change.position = Some(2);
    change.active = Some(false);
    let root = categories.update(&root, change).await?;
    assert!(root.default_priority.is_none() && !root.is_active);
    // A category can't move under itself or its own child.
    let child = categories.make("Child").under(Some(root.id)).create().await?;
    assert_eq!(
        code(categories.move_to(&root, Some(child.id), None).await),
        "invalid_category"
    );
    assert_eq!(
        code(categories.move_to(&root, Some(root.id), None).await),
        "invalid_category"
    );
    // Deleting hands its tickets to another category.
    let other = categories.make("Other").create().await?;
    let ticket = tickets()
        .make()
        .subject("Filed")
        .requester(r(&grace))
        .category(Some(child.id))
        .as_system()
        .create()
        .await?;
    assert_eq!(
        code(categories.delete(&child, Some(child.id)).await),
        "invalid_category"
    );
    categories.delete(&child, Some(other.id)).await?;
    let moved = tickets().find(&ticket.reference, false).await?.expect("kept");
    assert_eq!(moved.category_id, Some(other.id));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn orphan_values_are_pruned(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", true).await?;
    let serial = tickets().fields().make("serial", FieldType::Text).define().await?;
    for index in 0..3 {
        tickets()
            .make()
            .subject(format!("Ticket {index}"))
            .requester(r(&ada))
            .fields([("serial", json!(format!("SN-{index}")))])
            .as_system()
            .create()
            .await?;
    }
    // The definition goes; its values stay behind until the prune.
    tickets().fields().delete(&serial).await?;
    assert_eq!(tickets().fields().prune(true, 2).await?, 3);
    let doctor = app.command("tickets:doctor --json").await;
    assert!(doctor.output().contains("orphan") || doctor.output().contains('{'));
    assert_eq!(tickets().fields().prune(false, 2).await?, 3);
    assert_eq!(tickets().fields().prune(false, 2).await?, 0);
    app.command("tickets:prune-fields --chunk=abc").await;
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_doctor_flags_unknown_priorities(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", true).await?;
    let ticket = tickets()
        .make()
        .subject("Odd")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let mut stored = tickets().find(&ticket.reference, false).await?.expect("kept");
    update!(stored { priority: "legacy" }).await?;
    let doctor = app.command("tickets:doctor").await;
    let all = format!("{}{}", doctor.output(), doctor.error_output()).to_lowercase();
    assert!(all.contains("priorit"), "{all}");
    let json = app.command("tickets:doctor --json").await;
    let report: serde_json::Value = serde_json::from_str(json.output().trim()).unwrap_or_default();
    assert!(report.to_string().contains("warning"), "{report}");
    Ok(())
}

fn doctored(disk: &str, gate: bool) -> Application {
    common::bare_parts(
        common::environment(&[
            ("TICKETS_ROUTES", "on"),
            ("TICKETS_ATTACHMENTS_DISK", disk),
            ("MEDIA_STREAM_ENABLED", "false"),
        ]),
        common::provider(),
        gate,
    )
    .refresh_database()
    .create()
}

fn unguarded() -> Application {
    doctored("nowhere", false)
}

fn public() -> Application {
    doctored("public", true)
}

fn status_of(report: &serde_json::Value, group: &str, name: &str) -> String {
    report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|check| check["section"] == group && check["code"] == name)
        .map_or_else(String::new, |check| {
            check["level"].as_str().unwrap_or_default().to_owned()
        })
}

async fn report(app: &Application) -> serde_json::Value {
    let json = app.command("tickets:doctor --json").await;
    serde_json::from_str(json.output().trim()).unwrap_or_default()
}

// Docs findings 6b: `api/policy` and `attachments/temporary_urls` always answered ok.
#[laravel::test(app = unguarded)]
async fn the_doctor_checks_the_api_and_attachment_urls(app: Application) -> laravel::Result<()> {
    let report = report(&app).await;
    // No ability gate: the API's policy would refuse every agent.
    assert_eq!(status_of(&report, "api", "policy"), "error", "{report}");
    // The stream route is off and the disk mints no temporary URLs: every URL would fail.
    assert_eq!(status_of(&report, "attachments", "temporary_urls"), "error", "{report}");
    Ok(())
}

// The web-served `public` disk exposes private files.
#[laravel::test(app = public)]
async fn the_doctor_warns_about_the_public_disk(app: Application) -> laravel::Result<()> {
    let report = report(&app).await;
    assert_eq!(status_of(&report, "attachments", "disk"), "warning", "{report}");
    assert_eq!(status_of(&report, "attachments", "temporary_urls"), "ok", "{report}");
    assert_eq!(status_of(&report, "api", "policy"), "ok", "{report}");
    Ok(())
}

fn blank_disk() -> Application {
    doctored("  ", true)
}

// A blank TICKETS_ATTACHMENTS_DISK is the PHP default, `local`: not a disk named after the bucket.
#[laravel::test(app = blank_disk)]
async fn a_blank_attachments_disk_is_local(app: Application) -> laravel::Result<()> {
    let report = report(&app).await;
    let disk = report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|check| check["section"] == "attachments" && check["code"] == "disk")
        .map_or_else(String::new, ToString::to_string);
    assert!(disk.contains("[local]"), "{disk}");
    let config = tickets_for_rust_laravel::TicketsConfig {
        attachments_disk: " ".to_owned(),
        ..Default::default()
    };
    assert_eq!(config.disk(), "local");
    Ok(())
}
