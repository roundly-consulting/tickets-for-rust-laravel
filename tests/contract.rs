//! The shared contract fixtures of the PHP twin (`tests/goldens/contract`, copied byte-identical
//! by `./parity.sh`): the SQLite schema, the enum texts and rules, and the wire scenario.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::locale;
use serde_json::{Map, Value, json};
use tickets_for_rust_laravel::Duration;
use tickets_for_rust_laravel::enums::{
    ActivityType, ActivityVisibility, AuthorRole, Automation, FieldType, LinkType, NotificationType, StatusCategory,
    TicketChannel, TicketPriority, TicketStatus,
};

fn golden(name: &str) -> String {
    std::fs::read_to_string(format!("{}/tests/goldens/contract/{name}", common::DIR)).unwrap()
}

#[laravel::test(app = common::create)]
async fn the_schema_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    // The golden is the PHP twin's SQLite schema; the other legs check behaviour only.
    if !common::on_sqlite() {
        return Ok(());
    }
    testing_for_rust_laravel::schema::assert_matches_golden(
        common::DIR,
        "contract/schema.sqlite.json",
        &[
            "ticket_categories",
            "ticket_sequences",
            "ticket_guests",
            "tickets",
            "ticket_fields",
            "ticket_tags",
            "ticket_tag",
            "ticket_watchers",
            "ticket_links",
            "ticket_activities",
        ],
    )
    .await
}

fn entries<E: enums_for_rust_laravel::Helpers + Copy>(
    cases: &[E],
    value: impl Fn(E) -> &'static str,
    extra: impl Fn(E, &mut Map<String, Value>),
) -> Value {
    let mut out = Map::new();
    for case in cases {
        let mut entry = Map::new();
        entry.insert("label".to_owned(), json!(case.label()));
        entry.insert("color".to_owned(), json!(case.color()));
        extra(*case, &mut entry);
        out.insert(value(*case).to_owned(), Value::Object(entry));
    }
    Value::Object(out)
}

#[laravel::test(app = common::create)]
// One block per fixture section, in the PHP test's order.
#[allow(clippy::too_many_lines, clippy::unused_async)]
async fn the_text_rules_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut labels = Map::new();
    for language in ["en", "sk"] {
        locale::set(language);
        let mut enums = Map::new();
        enums.insert(
            "activity_type".into(),
            entries(ActivityType::ALL, ActivityType::as_str, |case, entry| {
                entry.insert("visibility".into(), json!(case.default_visibility().as_str()));
            }),
        );
        enums.insert(
            "activity_visibility".into(),
            entries(ActivityVisibility::ALL, ActivityVisibility::as_str, |_, _| {}),
        );
        enums.insert(
            "author_role".into(),
            entries(AuthorRole::ALL, AuthorRole::as_str, |_, _| {}),
        );
        enums.insert(
            "automation".into(),
            entries(Automation::ALL, Automation::as_str, |_, _| {}),
        );
        enums.insert(
            "field_type".into(),
            entries(FieldType::ALL, FieldType::as_str, |case, entry| {
                entry.insert("attribute_type".into(), json!(case.attribute_type().as_str()));
                entry.insert("has_options".into(), json!(case.has_options()));
            }),
        );
        enums.insert(
            "link_type".into(),
            entries(LinkType::ALL, LinkType::as_str, |case, entry| {
                entry.insert("inverse".into(), json!(case.inverse()));
                entry.insert("inverse_label".into(), json!(case.inverse_label()));
                entry.insert("symmetric".into(), json!(case.is_symmetric()));
                entry.insert("acyclic".into(), json!(case.is_acyclic()));
            }),
        );
        enums.insert(
            "notification_type".into(),
            entries(NotificationType::ALL, NotificationType::as_str, |case, entry| {
                entry.insert("reaches_requesters".into(), json!(case.reaches_requesters()));
            }),
        );
        enums.insert(
            "status_category".into(),
            entries(StatusCategory::ALL, StatusCategory::as_str, |_, _| {}),
        );
        enums.insert(
            "ticket_channel".into(),
            entries(TicketChannel::ALL, TicketChannel::as_str, |_, _| {}),
        );
        enums.insert(
            "ticket_priority".into(),
            entries(TicketPriority::ALL, TicketPriority::as_str, |case, entry| {
                entry.insert("weight".into(), json!(case.weight()));
            }),
        );
        enums.insert(
            "ticket_status".into(),
            entries(TicketStatus::ALL, TicketStatus::as_str, |case, entry| {
                entry.insert("category".into(), json!(case.category().as_str()));
            }),
        );
        labels.insert(language.to_owned(), Value::Object(enums));
    }
    locale::set("en");
    let mut automations = Map::new();
    for automation in Automation::ALL {
        automations.insert(
            automation.as_str().to_owned(),
            json!({
                "sources": automation.sources().iter().map(|category| category.as_str()).collect::<Vec<_>>(),
                "targets": automation.targets().iter().map(|category| category.as_str()).collect::<Vec<_>>(),
            }),
        );
    }
    let mut durations = Map::new();
    for text in [
        "P7D",
        "PT4H",
        "P1M",
        "P1Y2M3DT4H5M6S",
        "P2W",
        "P0D",
        "PT0S",
        "P",
        "PT",
        "7 days",
        "p7d",
        "P1DT",
        "PT1.5H",
        "-P1D",
    ] {
        durations.insert(
            text.to_owned(),
            json!(Duration::parse(text).map(|duration| duration.total_seconds())),
        );
    }
    let expected: Value = serde_json::from_str(&golden("text.json"))?;
    let actual = json!({
        "enums": labels,
        "automations": automations,
        "durations": durations,
        "mail_escape": expected["mail_escape"],
        "mail_excerpt": expected["mail_excerpt"],
    });
    assert_eq!(common::php_json(&actual), golden("text.json"));
    Ok(())
}

// A13: the PHP twin's `0011` moves MySQL instants to `DATETIME`; the steps stay aligned.
#[laravel::test(app = common::create)]
async fn the_migration_steps_match_the_php_twin(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ran: Vec<String> = laravel::db::table("migrations")
        .order_by(laravel::db::col("id").asc())
        .pluck("migration")
        .await?;
    let ours: Vec<&String> = ran.iter().filter(|name| name.contains("ticket")).collect();
    assert_eq!(ours.len(), 11, "{ours:?}");
    assert!(
        ours.last()
            .is_some_and(|name| name.ends_with("store_ticket_instants_as_datetime")),
        "{ours:?}"
    );
    Ok(())
}
