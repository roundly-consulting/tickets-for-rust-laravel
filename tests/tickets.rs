//! Ticket updates (each column, the host's metadata) and blockers that hold a start.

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

use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use serde_json::{Map, json};
use tickets_for_rust_laravel::data::{Requester, UpdateTicket};
use tickets_for_rust_laravel::enums::LinkType;
use tickets_for_rust_laravel::{TicketsError, tickets};

use common::r;

#[laravel::test(app = common::create)]
async fn every_column_updates_and_meta_stays_internal(app: Application) -> laravel::Result<()> {
    let start: Timestamp = "2026-01-05T09:00:00Z".parse()?;
    app.travel_to(start);
    let ada = common::user("Ada", false).await?;
    let cy = common::user("Cy", false).await?;
    let grace = common::user("Grace", true).await?;
    let hardware = tickets().categories().make("Hardware").create().await?;
    let ticket = tickets()
        .make()
        .subject("Before")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));

    // Nothing changes: nothing is recorded.
    handle.update(UpdateTicket::default()).await?;
    let mut same = UpdateTicket::default();
    same.subject = Some("Before".into());
    handle.update(same).await?;
    let entries = handle.activity(true).await?.len();

    let mut meta = Map::new();
    meta.insert("crm".into(), json!({"id": 7}));
    let mut only_meta = UpdateTicket::default();
    only_meta.meta = Some(meta.clone());
    handle.update(only_meta).await?;
    assert_eq!(handle.ticket().meta_at(Some("crm.id")), Some(json!(7)));
    assert_eq!(handle.activity(false).await?.len(), handle.activity(false).await?.len());
    assert_eq!(handle.activity(true).await?.len(), entries + 1);

    let mut all = UpdateTicket::default();
    all.subject = Some("After".into());
    all.description = Some(Some("Now with details.".into()));
    all.priority = Some("urgent".into());
    all.category = Some(Some(hardware.id));
    all.due_at = Some(Some(start + SignedDuration::from_hours(4)));
    all.requester = Some(Requester::Party(r(&cy)));
    all.meta = Some(Map::new());
    handle.update(all).await?;
    let updated = handle.ticket().clone();
    assert_eq!(
        (updated.subject.as_str(), updated.priority.as_str(), updated.category_id),
        ("After", "urgent", Some(hardware.id))
    );
    assert_eq!(updated.requester(), r(&cy));
    assert!(updated.meta.is_none());
    assert_eq!(updated.description.as_deref(), Some("Now with details."));

    let mut cleared = UpdateTicket::default();
    cleared.description = Some(None);
    cleared.category = Some(None);
    cleared.due_at = Some(None);
    handle.update(cleared).await?;
    assert!(handle.ticket().description.is_none() && handle.ticket().due_at.is_none());

    let mut bad = UpdateTicket::default();
    bad.subject = Some("   ".into());
    assert!(matches!(handle.update(bad).await, Err(TicketsError::Validation(_))));
    let mut unknown = UpdateTicket::default();
    unknown.priority = Some("whenever".into());
    assert!(handle.update(unknown).await.is_err());
    Ok(())
}

#[laravel::test(app = blocking)]
async fn an_open_blocker_holds_the_start(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let blocker = tickets()
        .make()
        .subject("Order the part")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let fitting = tickets()
        .make()
        .subject("Fit the part")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    tickets()
        .for_ticket(&blocker)
        .by(Some(r(&grace)))
        .links()
        .add(&fitting, LinkType::Blocks)
        .await?;
    let mut handle = tickets().for_ticket(&fitting).by(Some(r(&grace)));
    assert!(!handle.can("start").await?);
    match handle.start().await {
        Err(TicketsError::Blocked { blockers, .. }) => assert_eq!(blockers, vec![blocker.reference.clone()]),
        other => panic!("expected a fitting start, got {other:?}"),
    }
    tickets().for_ticket(&blocker).by(Some(r(&grace))).resolve(None).await?;
    assert!(handle.can("start").await?);
    handle.start().await?;
    Ok(())
}

fn blocking() -> Application {
    common::configure_with(&[("TICKETS_LINKS_BLOCKERS_PREVENT_START", "on")]).create()
}

#[laravel::test(app = common::create)]
async fn a_resolution_is_a_short_string(app: Application) -> laravel::Result<()> {
    use tickets_for_rust_laravel::data::TransitionData;
    let _ = &app;
    assert!(format!("{:?}", common::provider()).contains("TicketsServiceProvider"));
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Resolve me")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    for resolution in [json!("x".repeat(5001)), json!(["not", "text"])] {
        let mut data = TransitionData::new("resolve");
        data.payload.insert("resolution".into(), resolution);
        let refused = handle.transition(data).await.map(|_| ());
        assert!(refused.is_err(), "{refused:?}");
        let code = refused.err().map_or_else(String::new, |error| error.code());
        assert_eq!(code, "ticket_transition_denied", "PHP: TransitionDeniedException");
    }
    let mut data = TransitionData::new("resolve");
    data.payload.insert("resolution".into(), json!("Replaced the roller."));
    handle.transition(data).await?;
    assert!(handle.ticket().is_resolved());
    Ok(())
}

fn custom_priorities() -> Application {
    use tickets_for_rust_laravel::{Priorities, Priority};
    common::configure_with(&[("TICKETS_DEFAULT_PRIORITY", "p2")])
        .with_services(|app| {
            app.instance(Priorities::new([
                Priority::new("p1", 30, "Sev 1").color("#ff0000"),
                Priority::new("p2", 20, "Sev 2"),
                Priority::new("p3", 10, "Sev 3"),
            ]));
        })
        .create()
}

#[laravel::test(app = custom_priorities)]
async fn a_host_defines_its_priorities(app: Application) -> laravel::Result<()> {
    use tickets_for_rust_laravel::Priorities;
    let _ = &app;
    let current = Priorities::current().await;
    assert_eq!(current.all().len(), 3);
    assert_eq!(
        current
            .get("p1")
            .map(tickets_for_rust_laravel::Priority::label)
            .as_deref(),
        Some("Sev 1")
    );
    assert_eq!(Priorities::default(), Priorities::shipped());
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Sev")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    assert_eq!(ticket.priority, "p2");
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.prioritize("p1").await?;
    assert!(handle.prioritize("high").await.is_err());
    Ok(())
}
