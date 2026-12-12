//! The models: their factories, helpers and the trashed / kept conditions.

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
use serde_json::json;
use tickets_for_rust_laravel::enums::FieldType;
// Every model is re-exported at the crate root.
use tickets_for_rust_laravel::{
    Ticket, TicketActivity, TicketCategory, TicketField, TicketGuest, TicketLink, TicketSequence, TicketTag,
    TicketWatcher, tickets,
};

use common::r;

#[laravel::test(app = common::create)]
async fn factories_build_every_row(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ticket = Ticket::factory().create().await?;
    let other = Ticket::factory().create().await?;
    assert!(ticket.reference.starts_with("TCK-"));
    assert_eq!(ticket.requester().kind, "user");
    assert!(!ticket.is_merged() && !ticket.is_assigned() && !ticket.is_overdue());
    assert!(!ticket.is_resolved() && !ticket.is_closed() && !ticket.is_unresolved());
    assert_ne!(format!("{ticket:?}"), "");
    assert_eq!(ticket.clone().id, ticket.id);

    let activity = TicketActivity::factory().create().await;
    let link = TicketLink::factory().create().await;
    let _ = (format!("{activity:?}"), format!("{link:?}"));
    let category = TicketCategory::factory().create().await?;
    assert!(!category.trashed() && category.project().is_none() && category.default_assignee().is_none());
    assert_ne!(category.name_text(), "");
    let field = TicketField::factory().create().await?;
    assert!(field.project().is_none());
    assert!(field.option_list().is_empty() && field.rule_list().is_empty());
    let guest = TicketGuest::factory().create().await?;
    let tag = TicketTag::factory().create().await?;
    assert!(!tag.trashed() && tag.project().is_none());
    let watcher = TicketWatcher::factory().create().await?;
    assert_eq!(watcher.watcher().kind, "user");
    let sequence = TicketSequence::factory().create().await?;
    let _ = format!("{category:?}{field:?}{guest:?}{tag:?}{watcher:?}{sequence:?}{other:?}");

    assert_eq!(TicketCategory::query().filter(TicketCategory::kept()).count().await?, 1);
    assert_eq!(
        TicketCategory::query()
            .filter(TicketCategory::only_trashed())
            .count()
            .await?,
        0
    );
    assert_eq!(
        TicketField::query().filter(TicketField::only_trashed()).count().await?,
        0
    );
    assert_eq!(TicketGuest::query().filter(TicketGuest::kept()).count().await?, 1);
    assert_eq!(
        TicketGuest::query().filter(TicketGuest::only_trashed()).count().await?,
        0
    );
    assert_eq!(TicketTag::query().filter(TicketTag::kept()).count().await?, 1);
    assert_eq!(TicketTag::query().filter(TicketTag::only_trashed()).count().await?, 0);
    assert_eq!(Ticket::query().filter(Ticket::only_trashed()).count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn rows_written_by_the_api_read_back(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let acme = common::project("Acme", "SUP").await?;
    let category = tickets()
        .categories()
        .make("Hardware")
        .project(Some(r(&acme)))
        .defaults(None, Some(r(&grace)), None)
        .create()
        .await?;
    assert_eq!(category.project(), Some(r(&acme)));
    assert_eq!(category.default_assignee(), Some(r(&grace)));
    let field = tickets()
        .fields()
        .make("color", FieldType::Select)
        .options([("red", "Red")])
        .rules(["max:3"])
        .project(Some(r(&acme)))
        .define()
        .await?;
    assert_eq!(field.project(), Some(r(&acme)));
    assert_eq!(field.option_list().len(), 1);
    assert_eq!(field.rule_list(), vec!["max:3".to_owned()]);
    let tag = tickets().tags().find_or_create("VPN", Some(r(&acme))).await?;
    assert_eq!(tag.project(), Some(r(&acme)));

    let mut meta = serde_json::Map::new();
    meta.insert("source".into(), json!({"ids": [7, 8]}));
    let ticket = tickets()
        .make()
        .subject("Meta")
        .requester(r(&ada))
        .meta(meta)
        .by(Some(r(&grace)))
        .create()
        .await?;
    let other = tickets()
        .make()
        .subject("Other")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    assert_eq!(ticket.meta_at(Some("source.ids.1")), Some(json!(8)));
    assert!(ticket.has_meta("source.ids") && !ticket.has_meta("source.ids.9") && !ticket.has_meta("source.ids.x.y"));
    assert!(ticket.meta_at(None).is_some());
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.assign(r(&grace)).await?;
    let link = handle
        .links()
        .add(&other, tickets_for_rust_laravel::enums::LinkType::Blocks)
        .await?;
    assert_eq!(link.created_by(), Some(r(&grace)));
    let activity = handle.activity(true).await?;
    assert!(activity.iter().any(|entry| entry.actor() == Some(r(&grace))));
    let ticket = handle.ticket().clone();
    assert!(ticket.is_assigned() && ticket.is_unresolved());
    handle.resolve(None).await?;
    assert!(handle.ticket().is_resolved());
    handle.close(None).await?;
    assert!(handle.ticket().is_closed());
    Ok(())
}

// Docs findings 6b: the PHP factory's states (`requestedBy`, `assignedTo`, `inProject`, `inStatus`).
#[laravel::test(app = common::create)]
async fn the_ticket_factory_has_the_php_states(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let project = common::project("Apollo", "APL").await?;
    let ticket = Ticket::factory()
        .requested_by(&r(&ada))
        .assigned_to(&r(&grace))
        .in_project(&r(&project))
        .in_status("in_progress")
        .create()
        .await?;
    assert_eq!(ticket.requester(), r(&ada));
    assert_eq!(ticket.assignee(), Some(r(&grace)));
    assert!(ticket.assigned_at.is_some());
    assert_eq!(ticket.project(), Some(r(&project)));
    assert_eq!(ticket.status.as_deref(), Some("in_progress"));
    Ok(())
}
