//! The manager's whole surface through the fake (the PHP twin's feature tests): every operation
//! runs for real, is recorded, and is asserted; then the console commands and the doctor.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::too_many_lines, clippy::field_reassign_with_default)]

mod common;

use std::sync::Arc;

use indexmap::IndexMap;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use media_library_for_rust_laravel::data::AddMedia;
use serde_json::json;
use tickets_for_rust_laravel::data::{
    GuestData, ReplyData, Requester, TransitionData, UpdateCategory, UpdateField, UpdateTag, UpdateTicket,
};
use tickets_for_rust_laravel::enums::{FieldType, LinkType, TicketStatus};
use tickets_for_rust_laravel::events::TicketEvent;
use tickets_for_rust_laravel::{
    TicketAssignee, TicketParty, TicketProject, TicketsApi, TicketsError, TicketsFake, tickets,
};

use common::r;

// Every ticket event, read through the `TicketEvent` trait: (event, actor named).
static SEEN: std::sync::LazyLock<std::sync::Mutex<Vec<(&'static str, bool)>>> =
    std::sync::LazyLock::new(std::sync::Mutex::default);

macro_rules! through_the_trait {
    ($app:ident, $($name:ident),* $(,)?) => {
        $(
            $app.events().listen(async |event: laravel::event::Event<tickets_for_rust_laravel::events::$name>| -> laravel::Result<()> {
                assert!(!TicketEvent::ticket(&*event).reference.is_empty());
                let actor = TicketEvent::actor(&*event).is_some();
                SEEN.lock().unwrap().push((stringify!($name), actor));
                Ok(())
            });
        )*
    };
}

fn listening() -> Application {
    common::configure_with(&[])
        .with_services(|app| {
            through_the_trait!(
                app,
                GuestAccessRevoked,
                TicketAssigned,
                TicketAttachmentAdded,
                TicketAttachmentRemoved,
                TicketCategoryChanged,
                TicketClosed,
                TicketCommentDeleted,
                TicketCommentUpdated,
                TicketCreated,
                TicketDeleted,
                TicketDueDateChanged,
                TicketDueSoon,
                TicketFieldsChanged,
                TicketFirstResponded,
                TicketLinked,
                TicketMentioned,
                TicketMerged,
                TicketNoteAdded,
                TicketOverdue,
                TicketPriorityChanged,
                TicketReopened,
                TicketReplied,
                TicketRequesterChanged,
                TicketResolved,
                TicketRestored,
                TicketStatusChanged,
                TicketTagged,
                TicketUnassigned,
                TicketUnlinked,
                TicketUntagged,
                TicketUpdated,
                TicketWatcherAdded,
                TicketWatcherRemoved,
            );
        })
        .create()
}

// One walk through every manager operation and its fake assertion.
#[laravel::test(app = listening)]
async fn every_operation_runs_and_is_recorded(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    Box::pin(walk(&app)).await
}

struct World {
    fake: Arc<TicketsFake>,
    start: Timestamp,
    ada: common::User,
    grace: common::User,
    cy: common::User,
    ops: common::Team,
    acme: common::Project,
}

async fn walk(app: &Application) -> laravel::Result<()> {
    let fake = Arc::new(TicketsFake::new());
    app.swap_as(fake.clone() as Arc<dyn TicketsApi>);
    fake.assert_nothing_happened();
    let start: Timestamp = "2026-01-05T09:00:00Z".parse()?;
    app.travel_to(start);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let cy = common::user("Cy", false).await?;
    let ops = common::team("Ops", &[&grace]).await?;
    let acme = common::project("Acme", "SUP").await?;
    let w = World {
        fake,
        start,
        ada,
        grace,
        cy,
        ops,
        acme,
    };
    let (hardware, printers) = Box::pin(catalog(&w)).await?;
    Box::pin(lifecycle(&w, hardware, printers)).await?;
    Box::pin(guests_and_projects(app, &w)).await?;
    let seen = SEEN.lock().unwrap().clone();
    assert!(seen.len() > 40, "{seen:?}");
    assert!(
        seen.iter()
            .any(|(name, actor)| *name == "TicketAttachmentAdded" && *actor)
    );
    Ok(())
}

// Categories, fields and tags.
async fn catalog(w: &World) -> laravel::Result<(i64, i64)> {
    let fake = w.fake.clone();
    let start = w.start;
    let ada = w.ada.clone();
    let grace = w.grace.clone();
    let cy = w.cy.clone();
    let ops = w.ops.clone();
    let acme = w.acme.clone();
    let _ = (&fake, start, &ada, &grace, &cy, &ops, &acme);
    // Categories.
    let hardware = tickets()
        .categories()
        .make("Hardware")
        .defaults(Some("high".into()), Some(r(&grace)), Some("P1D".into()))
        .create()
        .await?;
    let printers = tickets()
        .categories()
        .make("Printers")
        .under(Some(hardware.id))
        .create()
        .await?;
    let spare = tickets().categories().make("Spare").create().await?;
    fake.assert_category_created(|category| category.id == hardware.id);
    let mut rename = UpdateCategory::default();
    rename.name = Some("Hardware & Devices".into());
    tickets().categories().update(&hardware, rename).await?;
    fake.assert_category_updated(Some(hardware.id));
    tickets()
        .categories()
        .move_to(&spare, Some(hardware.id), Some(0))
        .await?;
    fake.assert_category_moved(Some(spare.id));
    tickets().categories().delete(&spare, None).await?;
    fake.assert_category_deleted(Some(spare.id));
    tickets().categories().restore(&spare).await?;
    fake.assert_category_restored(Some(spare.id));
    assert!(tickets().categories().find(printers.id).await?.is_some());
    assert_eq!(tickets().categories().tree(None).await?.len(), 1);

    // Fields.
    let serial = tickets()
        .fields()
        .make("serial", FieldType::Text)
        .label("Serial")
        .rules(["min:3"])
        .category(Some(hardware.id))
        .define()
        .await?;
    tickets()
        .fields()
        .make("urgent", FieldType::Boolean)
        .requester_editable(true)
        .define()
        .await?;
    let legacy = tickets().fields().make("legacy", FieldType::Number).define().await?;
    fake.assert_field_defined(Some("serial"));
    let mut relabel = UpdateField::default();
    relabel.label = Some("Serial number".into());
    relabel.required = Some(true);
    tickets().fields().update(&serial, relabel).await?;
    fake.assert_field_updated(Some("serial"));
    tickets().fields().delete(&legacy).await?;
    fake.assert_field_deleted(Some("legacy"));
    tickets().fields().restore(&legacy).await?;
    fake.assert_field_restored(Some("legacy"));
    assert!(tickets().fields().find(serial.id).await?.is_some());
    assert!(tickets().fields().find_by_key("serial", None).await?.is_some());
    assert!(
        tickets()
            .fields()
            .for_category(&printers, None)
            .await?
            .contains_key("serial")
    );
    assert_eq!(tickets().fields().prune(true, 100).await?, 0);
    fake.assert_fields_pruned(Some(true), Some(100));

    // Tags.
    let vpn = tickets().tags().find_or_create("VPN", None).await?;
    let wifi = tickets()
        .tags()
        .create(tickets_for_rust_laravel::data::TagData {
            name: "Wi-Fi".into(),
            color: Some("#00ff00".into()),
            project: None,
        })
        .await?;
    fake.assert_tag_created(Some("Wi-Fi"));
    let vpn = tickets().tags().rename(&vpn, "VPN access").await?;
    let vpn = tickets().tags().recolor(&vpn, Some("#ff0000".into())).await?;
    tickets()
        .tags()
        .update(
            &wifi,
            UpdateTag {
                name: Some("WiFi".into()),
                color: Some(None),
            },
        )
        .await?;
    fake.assert_tag_updated(Some(wifi.id));
    assert!(tickets().tags().find(vpn.id).await?.is_some());
    assert!(tickets().tags().find_by_slug(&vpn.slug, None).await?.is_some());
    assert_eq!(tickets().tags().all(None).await?.len(), 2);
    tickets().tags().delete(&wifi).await?;
    fake.assert_tag_deleted(Some(wifi.id));
    Ok((hardware.id, printers.id))
}

// A ticket through every handle operation.
#[allow(clippy::too_many_lines)]
async fn lifecycle(w: &World, hardware: i64, printers: i64) -> laravel::Result<()> {
    let fake = w.fake.clone();
    let start = w.start;
    let ada = w.ada.clone();
    let grace = w.grace.clone();
    let cy = w.cy.clone();
    let ops = w.ops.clone();
    let acme = w.acme.clone();
    let _ = (&fake, start, &ada, &grace, &cy, &ops, &acme);
    // Tickets.
    let ticket = tickets()
        .make()
        .subject("Printer jammed")
        .description(Some("Paper jam.".into()))
        .requester(r(&ada))
        .category(Some(printers))
        .fields([("serial", json!("SN-1234")), ("urgent", json!(true))])
        .tags(["printer"])
        .watchers([r(&cy)])
        .attach([AddMedia::from_bytes(b"log line".to_vec(), "log.txt")])
        .by(Some(r(&grace)))
        .create()
        .await?;
    fake.assert_created(|created| created.reference == ticket.reference);
    let reference = ticket.reference.clone();
    let other = tickets()
        .project(r(&acme))
        .make()
        .subject("Invoice wrong")
        .requester(r(&cy))
        .by(Some(r(&cy)))
        .create()
        .await?;
    assert_eq!(other.reference, "SUP-1");
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    let mut update = UpdateTicket::default();
    update.subject = Some("Printer on floor 3 jammed".into());
    handle.update(update).await?;
    fake.assert_updated(Some(&reference));
    handle.prioritize("urgent").await?;
    fake.assert_prioritized(Some(&reference), Some("urgent"));
    handle.categorize(Some(hardware)).await?;
    fake.assert_categorized(Some(&reference), Some(hardware));
    handle.due(Some(start + SignedDuration::from_hours(2))).await?;
    fake.assert_due_set(Some(&reference));
    handle.change_requester(Requester::Party(r(&cy))).await?;
    handle.change_requester(Requester::Party(r(&ada))).await?;
    fake.assert_requester_changed(Some(&reference));
    handle.assign(r(&ops)).await?;
    fake.assert_assigned(Some(&reference), Some(&r(&ops)));
    handle.unassign().await?;
    fake.assert_unassigned(Some(&reference));
    handle.claim().await?;
    fake.assert_claimed(Some(&reference));

    let mut watchers = handle.watchers();
    watchers.add(r(&ada)).await?;
    watchers.watch().await?;
    assert!(watchers.has(&r(&grace)).await);
    watchers.unwatch().await?;
    watchers.remove(r(&cy)).await?;
    assert!(!watchers.all().await?.is_empty() && watchers.has(&r(&ada)).await && !watchers.has(&r(&cy)).await);
    fake.assert_watched(Some(&reference), None);
    fake.assert_unwatched(Some(&reference), None);

    let mut tags = handle.tags();
    tags.attach(["vpn-access", "network"]).await?;
    fake.assert_tagged(Some(&reference), None);
    tags.detach(["network"]).await?;
    fake.assert_untagged(Some(&reference), None);
    tags.sync(["printer", "vpn-access"]).await?;
    fake.assert_tags_synced(Some(&reference), None);
    assert_eq!(tags.all().await?.len(), 2);

    let mut links = handle.links();
    links.add(&other, LinkType::RelatesTo).await?;
    fake.assert_linked(Some(&reference), Some(LinkType::RelatesTo));
    assert_eq!(links.all().await?.len(), 1);
    links.remove(&other, LinkType::RelatesTo).await?;
    fake.assert_unlinked(Some(&reference), None);

    let mut attachments = handle.attachments();
    let media = attachments
        .add(AddMedia::from_bytes(b"photo".to_vec(), "photo.txt"))
        .await?;
    fake.assert_attached(Some(&reference));
    assert_eq!(attachments.all().await?.len(), 2);
    attachments.remove(media.uuid.to_string()).await?;
    fake.assert_attachment_removed(Some(&reference));

    let mut fields = handle.fields();
    fields.set("urgent", false).await?;
    let mut many = IndexMap::new();
    many.insert("serial".to_owned(), json!("SN-9999"));
    fields.set_many(many).await?;
    fake.assert_fields_set(Some(&reference), Some("serial"));
    assert_eq!(fields.get("serial").await?, Some(json!("SN-9999")));
    fields.forget(["urgent"]).await?;
    fake.assert_fields_forgotten(Some(&reference), Some("urgent"));
    assert_eq!(fields.missing(Some(r(&grace))).await?, Vec::<String>::new());
    fields.assert_required(Some(r(&grace))).await?;
    assert!(fields.definitions().await?.contains_key("serial"));
    assert!(fields.all().await?.contains_key("serial"));

    assert!(handle.can("start").await?);
    assert!(handle.allowed_transitions().await?.contains(&"start".to_owned()));
    handle.start().await?;
    handle.wait().await?;
    handle.resume().await?;
    handle.hold("Waiting for parts.").await?;
    handle.start().await?;
    assert_eq!(handle.status().await?, TicketStatus::InProgress);
    let note = handle.note(ReplyData::new("Internal.")).await?;
    fake.assert_noted(Some(&reference));
    let reply = handle.reply(ReplyData::new("On it."), None).await?;
    handle.edit_comment(&note, "Internal, edited.").await?;
    fake.assert_comment_updated(Some(note.id));
    handle.delete_comment(&reply).await?;
    fake.assert_comment_deleted(Some(reply.id));
    assert_eq!(handle.thread(true).await?.len(), 1);
    assert!(!handle.activity(true).await?.is_empty());
    handle
        .transition(TransitionData::new("resolve").reason("Fixed."))
        .await?;
    handle.reopen(Some("Again.".into())).await?;

    let merged = tickets()
        .make()
        .subject("Same printer")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let mut source = tickets().for_ticket(&merged).by(Some(r(&grace)));
    source.merge_into(&ticket, None).await?;
    fake.assert_merged(Some(&merged.reference), Some(&reference));
    handle.dismiss("Duplicate report.").await?;
    fake.assert_transitioned(Some(&reference), Some("dismiss"));

    let mut gone = tickets().for_ticket(&other).by(Some(r(&grace)));
    gone.delete().await?;
    fake.assert_deleted(Some("SUP-1"));
    assert!(tickets().find("SUP-1", false).await?.is_none());
    assert!(tickets().find_or_fail("SUP-1", true).await.is_ok());
    gone.restore().await?;
    fake.assert_restored(Some("SUP-1"));
    assert!(tickets().for_reference("SUP-1").await.is_ok());
    assert!(matches!(
        tickets().find_or_fail("TCK-99", false).await,
        Err(TicketsError::TicketNotFound { .. })
    ));
    Ok(())
}

// Guests, projects, host traits and the sweep.
async fn guests_and_projects(app: &Application, w: &World) -> laravel::Result<()> {
    let fake = w.fake.clone();
    let start = w.start;
    let ada = w.ada.clone();
    let grace = w.grace.clone();
    let cy = w.cy.clone();
    let ops = w.ops.clone();
    let acme = w.acme.clone();
    let _ = (&fake, start, &ada, &grace, &cy, &ops, &acme);
    // Guests.
    let fields = GuestData::new([("name", json!("Gus")), ("email", json!("Gus@Example.test"))]);
    let guest = tickets().guests().resolve(fields.clone()).await?;
    fake.assert_guest_resolved(|resolved| resolved.id == guest.id);
    assert!(tickets().guests().find(&fields).await?.is_some());
    tickets()
        .guests()
        .update(&guest, GuestData::new([("name", json!("Gus Grey"))]))
        .await?;
    fake.assert_guest_updated(Some(guest.id));
    let guest_ticket = tickets()
        .make()
        .subject("Locked out")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .as_system()
        .create()
        .await?;
    let mut guest_handle = tickets().for_ticket(&guest_ticket).as_system();
    guest_handle.revoke_guest_access().await?;
    fake.assert_guest_access_revoked(Some(&guest_ticket.reference));
    assert_eq!(tickets().guests().convert(&guest, r(&cy)).await?, 1);
    fake.assert_guest_converted(Some(guest.id));

    // Projects and visibility.
    let project = tickets().project(r(&acme));
    assert!(project.find("SUP-1").await?.is_some());
    assert!(project.for_reference("SUP-1").await.is_ok());
    assert_eq!(project.tickets()?.get().await?.len(), 1);
    assert!(
        !project.categories().await?.is_empty(),
        "global categories show in a project"
    );
    assert!(project.tags().await?.iter().all(|tag| tag.project_id.is_none()));
    assert!(project.fields(None).await?.contains_key("urgent"));
    assert!(!tickets().visible_to(&r(&ada)).await.get().await?.is_empty());

    // Host traits.
    assert!(!ada.requested_tickets().get().await?.is_empty());
    assert!(!grace.assigned_tickets().get().await?.is_empty());
    assert!(grace.watched_tickets().get().await?.len() <= 3);
    assert!(!ada.visible_tickets().await.get().await?.is_empty());
    assert_eq!(acme.tickets().get().await?.len(), 1);
    assert!(acme.ticket_categories().get().await?.is_empty());
    assert!(acme.ticket_fields().get().await?.is_empty());
    assert!(acme.ticket_tags().get().await?.is_empty());
    let opened = ada.open_ticket().subject("From the trait").as_system().create().await?;
    assert_eq!(opened.requester(), r(&ada));
    let in_project = acme
        .open_ticket()
        .subject("Project trait")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    assert!(in_project.reference.starts_with("SUP-"));
    assert_eq!(ops.ticket_assignee_name(), "Ops");
    assert!(!ops.can_be_agent() || ops.ticket_display_name().is_some());

    // The sweep.
    app.travel_to(start + SignedDuration::from_hours(5));
    let swept = tickets().sweep().await?;
    assert!(swept.overdue + swept.due_soon <= 3);
    assert!(fake.recorded(None).len() > 50);
    Ok(())
}

#[laravel::test(app = common::create)]
async fn events_name_their_ticket_and_actor(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let ticket = tickets()
        .make()
        .subject("Event")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let created = tickets_for_rust_laravel::events::TicketCreated {
        ticket: ticket.clone(),
        actor: Some(r(&ada)),
    };
    assert_eq!(created.ticket().reference, ticket.reference);
    assert_eq!(created.actor(), Some(&r(&ada)));
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_console_commands_run(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    let ada = common::user("Ada", false).await?;
    tickets()
        .make()
        .subject("Console")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    app.command("tickets:sweep").await.assert_successful();
    app.command("tickets:prune-fields --dry-run").await.assert_successful();
    app.command("tickets:prune-fields --chunk=50").await.assert_successful();
    app.command("tickets:install").await.assert_successful();
    let doctor = app.command("tickets:doctor").await;
    let _ = doctor.output();
    let json = app.command("tickets:doctor --json").await;
    assert!(json.output().contains('{'));
    Ok(())
}
