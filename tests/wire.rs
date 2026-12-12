//! The PHP twin's wire scenario (`tests/goldens/contract/wire.json`), step by step: references,
//! the lifecycle, errors, events, notifications, resources and the list filters.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

use std::sync::{LazyLock, Mutex};

use comments_for_rust_laravel::Comment;
use laravel::event::Event;
use laravel::model::Model;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value, json};
use tickets_for_rust_laravel::data::{GuestData, MergeResult, ReplyData, TransitionData};
use tickets_for_rust_laravel::enums::{AuthorRole, FieldType, LinkType};
use tickets_for_rust_laravel::events::*;
use tickets_for_rust_laravel::notifications::{DeliverTicketNotification, render};
use tickets_for_rust_laravel::resources::{self, Viewer};
use tickets_for_rust_laravel::{Ticket, TicketActivity, TicketField, TicketTag, TicketsError, tickets};

static EVENTS: LazyLock<Mutex<Vec<Value>>> = LazyLock::new(Mutex::default);
// What each event says through the `TicketEvent` trait: (event, ticket reference, actor named).
type Seen = (&'static str, String, bool);
static SEEN: LazyLock<Mutex<Vec<Seen>>> = LazyLock::new(Mutex::default);

/// A value as the PHP fixture writes it.
trait Wire {
    fn wire(&self) -> Value;
}

impl Wire for Ticket {
    fn wire(&self) -> Value {
        json!(self.reference)
    }
}

impl Wire for ModelRef {
    fn wire(&self) -> Value {
        json!({"type": self.kind, "id": tickets_for_rust_laravel::parties::int_key(&self.id)})
    }
}

impl<T: Wire> Wire for Option<T> {
    fn wire(&self) -> Value {
        self.as_ref().map_or(Value::Null, Wire::wire)
    }
}

impl<T: Wire> Wire for Vec<T> {
    fn wire(&self) -> Value {
        Value::Array(self.iter().map(Wire::wire).collect())
    }
}

impl Wire for String {
    fn wire(&self) -> Value {
        json!(self)
    }
}

impl Wire for bool {
    fn wire(&self) -> Value {
        json!(self)
    }
}

impl Wire for i64 {
    fn wire(&self) -> Value {
        json!(self)
    }
}

impl Wire for u64 {
    fn wire(&self) -> Value {
        json!(self)
    }
}

impl Wire for Timestamp {
    fn wire(&self) -> Value {
        json!(iso(*self))
    }
}

// The fixture's id formula is `id - first + 1` per table, and it marks no first row for tags
// and comments: their ids come out one higher than the stored ones.
impl Wire for TicketTag {
    fn wire(&self) -> Value {
        json!({"type": "TicketTag", "id": self.id + 1})
    }
}

impl Wire for Comment {
    fn wire(&self) -> Value {
        json!({"type": "comment", "id": self.id + 1})
    }
}

impl Wire for LinkType {
    fn wire(&self) -> Value {
        json!(self.as_str())
    }
}

impl Wire for AuthorRole {
    fn wire(&self) -> Value {
        json!(self.as_str())
    }
}

impl Wire for MergeResult {
    fn wire(&self) -> Value {
        json!({
            "source": self.source.reference,
            "target": self.target.reference,
            "comments": self.comments,
            "attachments": self.attachments,
        })
    }
}

impl Wire for media_library_for_rust_laravel::Media {
    fn wire(&self) -> Value {
        json!({"type": "media", "id": self.id})
    }
}

impl Wire for tickets_for_rust_laravel::TicketGuest {
    fn wire(&self) -> Value {
        json!({"type": "ticket_guest", "id": self.id})
    }
}

fn iso(at: Timestamp) -> String {
    at.strftime("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

macro_rules! through_the_trait {
    ($app:ident, $($name:ident),* $(,)?) => {
        $(
            $app.events().listen(async |event: Event<$name>| -> laravel::Result<()> {
                let reference = TicketEvent::ticket(&*event).reference.clone();
                let actor = TicketEvent::actor(&*event).is_some();
                SEEN.lock().unwrap().push((stringify!($name), reference, actor));
                Ok(())
            });
        )*
    };
}

macro_rules! capture {
    ($app:ident, $($name:ident { $($key:literal => $field:ident),* }),* $(,)?) => {
        $(
            $app.events().listen(async |event: Event<$name>| -> laravel::Result<()> {
                #[allow(unused_mut)]
                let mut entry = Map::new();
                entry.insert("event".into(), json!(stringify!($name)));
                $( entry.insert($key.into(), event.$field.wire()); )*
                EVENTS.lock().unwrap().push(Value::Object(entry));
                Ok(())
            });
        )*
    };
}

fn create() -> Application {
    common::configure_with(&[(
        "TICKETS_NOTIFICATIONS_URL",
        "https://desk.example.test/tickets/{reference}",
    )])
    .with_services(|app| {
        capture!(
            app,
            GuestAccessRevoked { "ticket" => ticket, "version" => version, "actor" => actor },
            GuestConverted { "guest" => guest, "user" => user, "tickets" => tickets, "actor" => actor },
            TicketAssigned { "ticket" => ticket, "assignee" => assignee, "actor" => actor },
            TicketAttachmentAdded { "ticket" => ticket, "media" => media, "actor" => actor },
            TicketAttachmentRemoved { "ticket" => ticket, "media" => media, "actor" => actor },
            TicketCategoryChanged { "ticket" => ticket, "from" => from, "to" => to, "actor" => actor },
            TicketClosed { "ticket" => ticket, "actor" => actor },
            TicketCommentDeleted { "ticket" => ticket, "comment" => comment, "actor" => actor },
            TicketCommentUpdated { "ticket" => ticket, "comment" => comment, "actor" => actor },
            TicketCreated { "ticket" => ticket, "actor" => actor },
            TicketDeleted { "ticket" => ticket, "actor" => actor },
            TicketDueDateChanged { "ticket" => ticket, "from" => from, "to" => to, "actor" => actor },
            TicketDueSoon { "ticket" => ticket, "dueAt" => due_at },
            TicketFieldsChanged { "ticket" => ticket, "keys" => keys, "actor" => actor },
            TicketFirstResponded { "ticket" => ticket, "comment" => comment, "actor" => actor },
            TicketLinked { "ticket" => ticket, "related" => related, "type" => kind, "actor" => actor },
            TicketMentioned { "ticket" => ticket, "comment" => comment, "mentioned" => mentioned },
            TicketMerged { "source" => source, "target" => target, "result" => result, "actor" => actor },
            TicketNoteAdded { "ticket" => ticket, "comment" => comment, "actor" => actor },
            TicketOverdue { "ticket" => ticket, "dueAt" => due_at },
            TicketPriorityChanged { "ticket" => ticket, "from" => from, "to" => to, "actor" => actor },
            TicketReopened { "ticket" => ticket, "actor" => actor },
            TicketReplied { "ticket" => ticket, "comment" => comment, "role" => role, "actor" => actor },
            TicketRequesterChanged { "ticket" => ticket, "requester" => requester, "actor" => actor },
            TicketResolved { "ticket" => ticket, "actor" => actor },
            TicketRestored { "ticket" => ticket, "actor" => actor },
            TicketStatusChanged {
                "ticket" => ticket, "transition" => transition, "from" => from, "to" => to,
                "actor" => actor, "system" => system
            },
            TicketTagged { "ticket" => ticket, "tags" => tags, "actor" => actor },
            TicketUnassigned { "ticket" => ticket, "assignee" => assignee, "actor" => actor },
            TicketUnlinked { "ticket" => ticket, "related" => related, "type" => kind, "actor" => actor },
            TicketUntagged { "ticket" => ticket, "tags" => tags, "actor" => actor },
            TicketUpdated { "ticket" => ticket, "changed" => changed, "actor" => actor },
            TicketWatcherAdded { "ticket" => ticket, "watcher" => watcher, "actor" => actor },
            TicketWatcherRemoved { "ticket" => ticket, "watcher" => watcher, "actor" => actor },
        );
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

fn error<T>(result: Result<T, TicketsError>) -> String {
    match result {
        Err(error) => error.to_string(),
        Ok(_) => panic!("expected the call to fail"),
    }
}

fn r<M: Model<Key = i64>>(model: &M) -> ModelRef {
    common::r(model)
}

async fn fresh(ticket: &Ticket) -> laravel::Result<Ticket> {
    Ok(Ticket::query().find(ticket.id).await?.unwrap())
}

fn date(at: Option<Timestamp>) -> Value {
    json!(at.map(iso))
}

#[laravel::test(app = create)]
async fn the_wire_matches_the_php_twin(app: Application) -> laravel::Result<()> {
    laravel::storage::fake("local")?;
    // The golden is the PHP twin's SQLite run (ids and key order); other legs check behaviour.
    if !common::on_sqlite() {
        return Ok(());
    }
    // Debug builds keep the whole scenario's state on the stack otherwise.
    Box::pin(scenario(&app)).await
}

// The scenario mirrors the PHP fixture test step by step.
#[allow(clippy::too_many_lines)]
async fn scenario(app: &Application) -> laravel::Result<()> {
    let start: Timestamp = "2026-01-05T09:00:00Z".parse()?;
    let at = |minutes: i64| {
        app.travel_to(start + SignedDuration::from_mins(minutes));
    };
    at(0);
    EVENTS.lock().unwrap().clear();
    SEEN.lock().unwrap().clear();
    // The PHP fixture fakes notifications: whether one goes out is decided as it is sent, its
    // content rendered at the end. The queue fake keeps the jobs for that.
    let queue = laravel::queue::fake().only::<DeliverTicketNotification>();

    let ada = laravel::model::create!(common::User {
        name: Some("Ada".to_owned()),
        email: Some("ada@example.test".to_owned()),
        is_agent: false,
        password: "",
    })
    .await?;
    let grace = laravel::model::create!(common::User {
        name: Some("Grace".to_owned()),
        email: Some("grace@example.test".to_owned()),
        is_agent: true,
        password: "",
    })
    .await?;
    let cy = laravel::model::create!(common::User {
        name: Some("Cy".to_owned()),
        email: Some("cy@example.test".to_owned()),
        is_agent: false,
        password: "",
    })
    .await?;
    let linus = laravel::model::create!(common::User {
        name: Some("Linus".to_owned()),
        email: Some("linus@example.test".to_owned()),
        is_agent: true,
        password: "",
    })
    .await?;
    let ops = common::team("Ops", &[]).await?;
    let acme = common::project("Acme", "SUP").await?;
    let (ada_r, grace_r, cy_r, linus_r) = (r(&ada), r(&grace), r(&cy), r(&linus));

    let hardware = tickets()
        .categories()
        .make(vec![
            ("en".to_owned(), "Hardware".to_owned()),
            ("sk".to_owned(), "Hardvér".to_owned()),
        ])
        .defaults(Some("high".into()), Some(grace_r.clone()), Some("P1D".into()))
        .create()
        .await?;
    let printers = tickets()
        .categories()
        .make("Printers")
        .under(Some(hardware.id))
        .create()
        .await?;

    tickets()
        .fields()
        .make("serial", FieldType::Text)
        .label(vec![
            ("en".to_owned(), "Serial number".to_owned()),
            ("sk".to_owned(), "Sériové číslo".to_owned()),
        ])
        .required(true)
        .rules(["min:3"])
        .category(Some(hardware.id))
        .define()
        .await?;
    tickets()
        .fields()
        .make("model", FieldType::Select)
        .options([("laserjet", "LaserJet"), ("inkjet", "Inkjet")])
        .category(Some(hardware.id))
        .define()
        .await?;
    tickets()
        .fields()
        .make("urgent", FieldType::Boolean)
        .requester_editable(true)
        .define()
        .await?;
    tickets()
        .fields()
        .make("order_no", FieldType::Number)
        .agent_only()
        .define()
        .await?;

    let mut errors = Map::new();
    let make = || tickets().make();
    errors.insert(
        "missing_required".into(),
        json!(error(
            make()
                .subject("No serial")
                .requester(ada_r.clone())
                .category(Some(printers.id))
                .as_system()
                .create()
                .await
        )),
    );
    errors.insert(
        "not_editable".into(),
        json!(error(
            make()
                .subject("Requester serial")
                .requester(ada_r.clone())
                .category(Some(printers.id))
                .fields([("serial", json!("SN-1"))])
                .by(Some(ada_r.clone()))
                .create()
                .await
        )),
    );
    errors.insert(
        "field_rule".into(),
        json!(error(
            make()
                .subject("Short serial")
                .requester(ada_r.clone())
                .category(Some(printers.id))
                .fields([("serial", json!("ab"))])
                .by(Some(grace_r.clone()))
                .create()
                .await
        )),
    );
    errors.insert(
        "unknown_field".into(),
        json!(error(
            make()
                .subject("Unknown")
                .requester(ada_r.clone())
                .fields([("nope", json!(1))])
                .by(Some(ada_r.clone()))
                .create()
                .await
        )),
    );
    errors.insert(
        "select_option".into(),
        json!(error(
            make()
                .subject("Bad model")
                .requester(ada_r.clone())
                .category(Some(printers.id))
                .fields([("serial", json!("SN-1")), ("model", json!("dot"))])
                .as_system()
                .create()
                .await
        )),
    );
    errors.insert(
        "subject".into(),
        json!(error(
            make()
                .subject("")
                .requester(ada_r.clone())
                .by(Some(ada_r.clone()))
                .create()
                .await
        )),
    );

    let a = make()
        .subject("Printer on floor 3 is jammed")
        .description(Some("Paper jam E-102.".into()))
        .requester(ada_r.clone())
        .category(Some(printers.id))
        .fields([
            ("serial", json!("SN-12345")),
            ("model", json!("laserjet")),
            ("urgent", json!(true)),
        ])
        .tags(["printer", "Floor 3"])
        .channel(Some("email".into()))
        .by(Some(grace_r.clone()))
        .create()
        .await?;
    at(5);
    let b = make()
        .subject("Cannot log in")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("Gus@Example.test")),
        ]))
        .channel(Some("web".into()))
        .as_system()
        .create()
        .await?;
    let c = tickets()
        .project(r(&acme))
        .make()
        .subject("Invoice wrong")
        .requester(cy_r.clone())
        .priority(Some("urgent".into()))
        .by(Some(cy_r.clone()))
        .create()
        .await?;
    let d = tickets()
        .project(r(&acme))
        .make()
        .subject("Invoice wrong again")
        .requester(cy_r.clone())
        .by(Some(cy_r.clone()))
        .create()
        .await?;

    let mut references = Vec::new();
    for ticket in [&a, &b, &c, &d] {
        let ticket = fresh(ticket).await?;
        references.push(json!({
            "reference": ticket.reference,
            "number": ticket.number,
            "sequence_scope": ticket.sequence_scope,
            "status": ticket.status,
            "priority": ticket.priority,
            "channel": ticket.channel,
            "category": ticket.category_id,
            "requester": ticket.requester().wire(),
            "assignee": ticket.assignee().wire(),
            "project": ticket.project().wire(),
            "due_at": date(ticket.due_at),
            "assigned_at": date(ticket.assigned_at),
            "last_activity_at": date(ticket.last_activity_at),
        }));
    }

    let on = |ticket: &Ticket, who: &ModelRef| tickets().for_ticket(ticket).by(Some(who.clone()));
    at(10);
    on(&a, &grace_r).start().await?;
    at(11);
    on(&a, &grace_r)
        .reply(
            ReplyData::new("A technician is on the way."),
            Some(TransitionData::new("wait")),
        )
        .await?;
    at(12);
    on(&a, &grace_r)
        .note(ReplyData::new("Roller worn out, @Cy knows."))
        .await?;
    at(13);
    on(&a, &ada_r).reply(ReplyData::new("Still jammed."), None).await?;
    at(14);
    on(&a, &grace_r).hold("Waiting for the spare part.").await?;
    at(15);
    on(&a, &grace_r).resume().await?;
    at(16);
    on(&a, &grace_r).resolve(Some("Roller replaced.".into())).await?;
    at(17);
    on(&a, &ada_r).reopen(Some("It jams again.".into())).await?;
    at(18);
    on(&a, &grace_r).resolve(None).await?;
    at(19);
    on(&a, &ada_r).close(None).await?;

    errors.insert(
        "reply_closed".into(),
        json!(error(on(&a, &ada_r).reply(ReplyData::new("Hello?"), None).await)),
    );
    errors.insert(
        "unknown_transition".into(),
        json!(error(
            tickets()
                .for_ticket(&b)
                .as_system()
                .transition(TransitionData::new("teleport"))
                .await
        )),
    );
    errors.insert(
        "hold_without_reason".into(),
        json!(error(on(&b, &grace_r).hold("").await.map(|_| ()))),
    );

    at(20);
    on(&b, &grace_r).assign(r(&ops)).await?;
    at(21);
    on(&b, &linus_r).claim().await?;
    on(&b, &grace_r).watchers().add(cy_r.clone()).await?;
    on(&b, &grace_r).tags().sync(["login", "urgent"]).await?;
    on(&c, &grace_r).links().add(&b, LinkType::Blocks).await?;
    on(&d, &grace_r).links().add(&c, LinkType::RelatesTo).await?;
    errors.insert(
        "link_cycle".into(),
        json!(error(on(&b, &grace_r).links().add(&c, LinkType::Blocks).await)),
    );
    errors.insert(
        "link_self".into(),
        json!(error(on(&b, &grace_r).links().add(&b, LinkType::RelatesTo).await)),
    );
    at(22);
    on(&b, &grace_r).prioritize("low").await?;
    on(&b, &grace_r)
        .due(Some(start + SignedDuration::from_hours(26)))
        .await?;
    on(&b, &grace_r).unassign().await?;

    at(25);
    on(&d, &cy_r).reply(ReplyData::new("Same as SUP-1."), None).await?;
    let merge = on(&d, &grace_r).merge_into(&c, Some("Duplicate".into())).await?;
    errors.insert(
        "merge_merged".into(),
        json!(error(on(&d, &grace_r).merge_into(&c, None).await)),
    );

    on(&c, &grace_r)
        .due(Some(start + SignedDuration::from_hours(3)))
        .await?;
    at(60);
    let soon = tickets().sweep().await?;
    at(200);
    let late = tickets().sweep().await?;

    let mut states = Map::new();
    for ticket in [&a, &b, &c, &d] {
        let ticket = fresh(ticket).await?;
        let merged_into = match ticket.merged_into_id {
            Some(id) => Ticket::query().find(id).await?.map(|target| target.reference),
            None => None,
        };
        let handle = tickets().for_ticket(&ticket);
        let tags: Vec<String> = {
            let mut tags = handle.tags().all().await?;
            tags.sort_by(|x, y| x.name.cmp(&y.name));
            tags.into_iter().map(|tag| tag.slug).collect()
        };
        let watchers: Vec<Value> = handle
            .watchers()
            .all()
            .await?
            .into_iter()
            .map(|watch| json!({"watcher": {"type": watch.watcher_type, "id": watch.watcher_id}, "auto": watch.auto}))
            .collect();
        let fields = handle.fields().all().await?;
        let thread: Vec<Value> = handle
            .thread(true)
            .await?
            .into_iter()
            .map(|comment| {
                json!({
                    "body": comment.comment,
                    "author": comment.actor_type.clone().map(|kind| json!({"type": kind, "id": comment.actor_id})),
                    "status": comment.status,
                    "meta": comment.meta,
                })
            })
            .collect();
        let activity: Vec<Value> = TicketActivity::query()
            .filter(TicketActivity::ticket_id.eq(ticket.id))
            .order_by(TicketActivity::occurred_at.asc())
            .order_by(TicketActivity::id.asc())
            .get()
            .await?
            .into_iter()
            .map(|entry| {
                json!({
                    "type": entry.kind.as_str(),
                    "visibility": entry.visibility.as_str(),
                    "system": entry.is_system,
                    "actor": entry.actor_type.clone().map(|kind| json!({"type": kind, "id": entry.actor_id})),
                    "properties": entry.properties.clone().unwrap_or_else(|| json!([])),
                    "occurred_at": iso(entry.occurred_at),
                })
            })
            .collect();
        states.insert(
            ticket.reference.clone(),
            json!({
                "status": ticket.status,
                "priority": ticket.priority,
                "assignee": ticket.assignee().wire(),
                "due_at": date(ticket.due_at),
                "first_responded_at": date(ticket.first_responded_at),
                "resolved_at": date(ticket.resolved_at),
                "closed_at": date(ticket.closed_at),
                "last_activity_at": date(ticket.last_activity_at),
                "merged_into": merged_into,
                "guest_access_version": ticket.guest_access_version,
                "due_soon_notified_at": date(ticket.due_soon_notified_at),
                "overdue_notified_at": date(ticket.overdue_notified_at),
                "tags": tags,
                "watchers": watchers,
                "fields": if fields.is_empty() { json!([]) } else { json!(fields) },
                "thread": thread,
                "activity": activity,
            }),
        );
    }

    let channels = tickets_for_rust_laravel::TicketsConfig::current().notification_channels();
    let mut notifications: Vec<Value> = Vec::new();
    for pushed in queue.pushed::<DeliverTicketNotification>() {
        let Some(notification) = render(pushed.job()).await? else {
            continue;
        };
        notifications.push(json!({
            "to": notification.recipient.wire(),
            "channels": channels,
            "data": notification.payload,
            "mail": {
                "subject": notification.subject,
                "greeting": notification.greeting,
                "lines": notification.lines,
                "action": notification.action.as_ref().map(|(text, url)| json!({"text": text, "url": url})),
            },
        }));
    }
    notifications.sort_by_key(|entry| {
        (
            entry["data"]["ticket"].as_str().unwrap_or_default().to_owned(),
            entry["data"]["type"].as_str().unwrap_or_default().to_owned(),
            entry["to"]["type"].as_str().unwrap_or_default().to_owned(),
            entry["to"]["id"].as_i64().unwrap_or_default(),
        )
    });

    at(201);
    let a_now = fresh(&a).await?;
    let grace_view = Viewer::user(grace_r.clone()).await;
    let ada_view = Viewer::user(ada_r.clone()).await;
    let cy_view = Viewer::user(cy_r.clone()).await;
    let agent = resources::ticket(&a_now, &grace_view, true).await?;
    let requester = resources::ticket(&a_now, &ada_view, true).await?;
    let guest_ticket = resources::ticket(&fresh(&b).await?, &grace_view, false).await?;
    let mut comments = Vec::new();
    for comment in tickets().for_ticket(&a_now).thread(true).await? {
        comments.push(resources::comment(&comment, &a_now, &grace_view).await);
    }
    let b_now = fresh(&b).await?;
    let mut public_activity = Vec::new();
    for entry in tickets().for_ticket(&b_now).activity(false).await? {
        public_activity.push(resources::activity(&entry, &b_now, &cy_view).await);
    }
    let mut categories = Vec::new();
    for node in tickets().categories().tree(None).await? {
        categories.push(resources::category_node(&node, &grace_view).await);
    }
    let fields: Vec<Value> = TicketField::query()
        .order_by(TicketField::position.asc())
        .order_by(TicketField::id.asc())
        .get()
        .await?
        .iter()
        .map(|field| resources::field(field, &ada_view))
        .collect();

    let mut index = Map::new();
    let hardware_id = hardware.id;
    let acme_id = acme.id;
    for (name, query, viewer) in [
        ("agent:default", String::new(), &grace_view),
        ("agent:status", "filter[status]=closed,pending".to_owned(), &grace_view),
        (
            "agent:category",
            format!("filter[category]={hardware_id}&filter[category_descendants]=1"),
            &grace_view,
        ),
        ("agent:assignee_none", "filter[assignee]=none".to_owned(), &grace_view),
        ("agent:assignee_me", "filter[assignee]=me".to_owned(), &grace_view),
        ("agent:priority_sort", "sort=-priority,number".to_owned(), &grace_view),
        (
            "agent:project",
            format!("filter[project]=project:{acme_id}"),
            &grace_view,
        ),
        ("agent:project_none", "filter[project]=none".to_owned(), &grace_view),
        ("agent:tag", "filter[tag]=login".to_owned(), &grace_view),
        ("agent:search", "filter[search]=invoice".to_owned(), &grace_view),
        ("agent:search_reference", "filter[search]=sup-2".to_owned(), &grace_view),
        ("agent:merged", "filter[merged]=true".to_owned(), &grace_view),
        ("agent:overdue", "filter[overdue]=true".to_owned(), &grace_view),
        ("agent:due_to", "filter[due_to]=2026-01-05".to_owned(), &grace_view),
        ("agent:field", "filter[fields.serial]=SN-12345".to_owned(), &grace_view),
        ("agent:field_flag", "filter[fields.urgent]=1".to_owned(), &grace_view),
        (
            "agent:status_category",
            "filter[status_category]=open,active,waiting".to_owned(),
            &grace_view,
        ),
        ("agent:channel", "filter[channel]=web".to_owned(), &grace_view),
        (
            "agent:bad_date",
            "filter[created_from]=yesterdayish".to_owned(),
            &grace_view,
        ),
        ("requester:default", String::new(), &ada_view),
        ("requester:cy", "sort=number".to_owned(), &cy_view),
        ("requester:watching", "filter[watching]=me".to_owned(), &cy_view),
        ("requester:tag", "filter[tag]=login".to_owned(), &cy_view),
    ] {
        let listed = match tickets_for_rust_laravel::index::tickets(&query, viewer, false).await {
            // Ties break by key, as the API's index does.
            Ok(query) => json!(
                query
                    .order_by(Ticket::id.asc())
                    .get()
                    .await?
                    .into_iter()
                    .map(|ticket| ticket.reference)
                    .collect::<Vec<_>>()
            ),
            Err(TicketsError::Validation(errors)) => {
                json!(format!("ValidationException: {}", TicketsError::Validation(errors)))
            }
            Err(TicketsError::Query(error)) => json!(format!("UnknownFilter: {error}")),
            Err(other) => json!(format!("{other:?}")),
        };
        index.insert(name.to_owned(), listed);
    }

    let seen = SEEN.lock().unwrap().clone();
    assert!(seen.iter().all(|(_, reference, _)| !reference.is_empty()));
    assert!(seen.iter().any(|(name, _, actor)| *name == "TicketCreated" && *actor));
    assert!(seen.iter().any(|(name, _, actor)| *name == "TicketOverdue" && !*actor));
    let events = EVENTS.lock().unwrap().clone();
    let converted = events.iter().filter(|event| event["event"] == "GuestConverted").count();
    assert_eq!(seen.len() + converted, events.len());
    let actual = json!({
        "references": references,
        "errors": errors,
        "merge": merge.wire(),
        "sweeps": [json!(soon), json!(late)],
        "tickets": states,
        "events": events,
        "notifications": notifications,
        "resources": {
            "agent": agent,
            "requester": requester,
            "guest_ticket": guest_ticket,
            "comments": comments,
            "public_activity": public_activity,
            "categories": categories,
            "fields": fields,
        },
        "index": index,
    });
    let expected = std::fs::read_to_string(format!("{}/tests/goldens/contract/wire.json", common::DIR))?;
    let rendered = common::php_json(&actual);
    if rendered != expected {
        std::fs::write(format!("{}/target/wire.actual.json", common::DIR), &rendered)?;
    }
    assert!(rendered == expected, "wire differs: see target/wire.actual.json");
    Ok(())
}
