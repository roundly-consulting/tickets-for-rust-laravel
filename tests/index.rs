//! The ticket list's filters and sorts (the PHP `TicketIndexQuery`), straight on `index::tickets`.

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
use laravel::time::{SignedDuration, Timestamp};
use serde_json::json;
use tickets_for_rust_laravel::enums::FieldType;
use tickets_for_rust_laravel::index;
use tickets_for_rust_laravel::resources::Viewer;
use tickets_for_rust_laravel::{Ticket, TicketsError, tickets};

use common::r;

async fn references(query: &str, viewer: &Viewer, manage: bool) -> Result<Vec<String>, TicketsError> {
    let mut found: Vec<String> = Box::pin(index::tickets(query, viewer, manage))
        .await?
        .get()
        .await?
        .into_iter()
        .map(|ticket: Ticket| ticket.reference)
        .collect();
    found.sort();
    Ok(found)
}

#[laravel::test(app = common::create)]
async fn every_filter_narrows_the_list(app: Application) -> laravel::Result<()> {
    Box::pin(filters(&app)).await
}

#[allow(clippy::too_many_lines)]
async fn filters(app: &Application) -> laravel::Result<()> {
    let start: Timestamp = "2026-01-05T09:00:00Z".parse()?;
    app.travel_to(start);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ops = common::team("Ops", &[&grace]).await?;
    let acme = common::project("Acme", "SUP").await?;
    let hardware = tickets().categories().make("Hardware").create().await?;
    let printers = tickets()
        .categories()
        .make("Printers")
        .under(Some(hardware.id))
        .create()
        .await?;
    for (key, kind) in [
        ("serial", FieldType::Text),
        ("count", FieldType::Number),
        ("ratio", FieldType::Decimal),
        ("urgent", FieldType::Boolean),
        ("seen", FieldType::Date),
        ("color", FieldType::Select),
    ] {
        let mut field = tickets().fields().make(key, kind);
        if kind == FieldType::Select {
            field = field.options([("red", "Red"), ("blue", "Blue")]);
        }
        field.define().await?;
    }
    tickets()
        .fields()
        .make("internal", FieldType::Text)
        .requester_visible(false)
        .define()
        .await?;

    let one = tickets()
        .make()
        .subject("Printer jammed on floor 3")
        .requester(r(&ada))
        .category(Some(printers.id))
        .priority(Some("high".into()))
        .assignee(Some(r(&ops)))
        .channel(Some("email".into()))
        .tags(["printer"])
        .fields([
            ("serial", json!("SN-1")),
            ("count", json!(3)),
            ("ratio", json!(0.25)),
            ("urgent", json!(true)),
            ("seen", json!("2026-01-03")),
            ("color", json!("red")),
            ("internal", json!("x")),
        ])
        .by(Some(r(&grace)))
        .create()
        .await?;
    let two = tickets()
        .make()
        .subject("VPN down")
        .requester(r(&ada))
        .category(Some(hardware.id))
        .priority(Some("low".into()))
        .fields([
            ("count", json!(9)),
            ("urgent", json!(false)),
            ("seen", json!("2026-02-01")),
        ])
        .watchers([r(&grace)])
        .by(Some(r(&grace)))
        .create()
        .await?;
    let three = tickets()
        .project(r(&acme))
        .make()
        .subject("Invoice")
        .requester(r(&grace))
        .assignee(Some(r(&grace)))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&one).by(Some(r(&grace)));
    handle.due(Some(start + SignedDuration::from_hours(1))).await?;
    handle.start().await?;
    let mut later = tickets().for_ticket(&two).by(Some(r(&grace)));
    later.due(Some(start + SignedDuration::from_hours(72))).await?;
    later.resolve(None).await?;
    let gone = tickets()
        .make()
        .subject("Removed")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    tickets().for_ticket(&gone).by(Some(r(&grace))).delete().await?;
    app.travel_to(start + SignedDuration::from_hours(2));

    let agent = Viewer::user(r(&grace)).await;
    let requester = Viewer::user(r(&ada)).await;
    let (a, b, c) = (one.reference.as_str(), two.reference.as_str(), three.reference.as_str());
    let mut all = vec![a.to_owned(), b.to_owned(), c.to_owned()];
    all.sort();
    let user = |id: i64| format!("user:{id}");
    let cases: Vec<(String, Vec<&str>)> = vec![
        (String::new(), vec![a, b, c]),
        ("filter[status]=in_progress".into(), vec![a]),
        ("filter[status_category]=resolved".into(), vec![b]),
        ("filter[status_category]=active,open".into(), vec![a, c]),
        ("filter[priority]=high,urgent".into(), vec![a]),
        (format!("filter[category]={}", hardware.id), vec![b]),
        (
            format!("filter[category]={}&filter[category_descendants]=1", hardware.id),
            vec![a, b],
        ),
        (format!("filter[assignee]=team:{}", ops.id), vec![a]),
        ("filter[assignee]=me".into(), vec![c]),
        ("filter[assignee]=none".into(), vec![b]),
        (format!("filter[requester]={}", user(ada.id)), vec![a, b]),
        (format!("filter[project]=project:{}", acme.id), vec![c]),
        ("filter[project]=none".into(), vec![a, b]),
        ("filter[watching]=me".into(), vec![b, c]),
        ("filter[overdue]=1".into(), vec![a]),
        ("filter[overdue]=0".into(), vec![a, b, c]),
        ("filter[due_from]=2026-01-06".into(), vec![b]),
        ("filter[due_to]=2026-01-06".into(), vec![a]),
        ("filter[created_from]=2026-01-05".into(), vec![a, b, c]),
        ("filter[created_to]=2026-01-04".into(), vec![]),
        ("filter[channel]=email".into(), vec![a]),
        ("filter[merged]=0".into(), vec![a, b, c]),
        ("filter[merged]=1".into(), vec![]),
        ("filter[search]=printer".into(), vec![a]),
        (format!("filter[search]={a}"), vec![a]),
        ("filter[tag]=printer".into(), vec![a]),
        ("filter[fields.serial]=SN-1".into(), vec![a]),
        ("filter[fields.count]=9".into(), vec![b]),
        ("filter[fields.count.from]=2&filter[fields.count.to]=5".into(), vec![a]),
        ("filter[fields.ratio.from]=0.1".into(), vec![a]),
        ("filter[fields.urgent]=false".into(), vec![b]),
        ("filter[fields.urgent]=yes".into(), vec![a]),
        ("filter[fields.seen.from]=2026-01-10".into(), vec![b]),
        ("filter[fields.seen.to]=2026-01-10".into(), vec![a]),
        ("filter[fields.color]=red".into(), vec![a]),
        ("filter[fields.internal]=x".into(), vec![a]),
    ];
    let mut wrong = Vec::new();
    for (query, expected) in &cases {
        let found = references(query, &agent, false).await?;
        let mut expected: Vec<String> = expected.iter().map(|reference| (*reference).to_owned()).collect();
        expected.sort();
        if found != expected {
            wrong.push(format!("{query}: {found:?} != {expected:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    // Sorts.
    for sort in [
        "priority",
        "-priority",
        "number",
        "-due_at",
        "created_at",
        "-updated_at",
        "last_activity_at",
    ] {
        assert_eq!(references(&format!("sort={sort}"), &agent, false).await?, all, "{sort}");
    }
    // Trashed tickets show to a manager who asks.
    assert_eq!(
        references("filter[trashed]=only", &agent, true).await?,
        vec![gone.reference.clone()]
    );
    assert_eq!(references("filter[trashed]=with", &agent, true).await?.len(), 4);

    // A requester sees their own tickets, never the agent-only filters.
    assert_eq!(
        references("", &requester, false).await?,
        vec![a.to_owned(), b.to_owned()]
    );
    for query in [
        "filter[tag]=printer",
        "filter[fields.internal]=x",
        "sort=last_activity_at",
        "filter[nope]=1",
    ] {
        assert!(
            matches!(references(query, &requester, false).await, Err(TicketsError::Query(_))),
            "{query}"
        );
    }
    // Bad values.
    for query in ["filter[due_from]=someday", "filter[created_to]=31/12/2026"] {
        assert!(
            matches!(references(query, &agent, false).await, Err(TicketsError::Validation(_))),
            "{query}"
        );
    }
    assert!(matches!(
        references("filter[assignee]=robot:1", &agent, false).await,
        Err(TicketsError::UnknownAlias { .. })
    ));
    assert_eq!(
        references("filter[requester]=user:999", &agent, false).await?,
        Vec::<String>::new()
    );
    assert_eq!(
        references("filter[category]=999", &agent, false).await?,
        Vec::<String>::new()
    );
    Ok(())
}
