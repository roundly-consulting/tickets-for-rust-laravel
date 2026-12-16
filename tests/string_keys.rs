//! The key-type builds: host models keyed by UUID or ULID (`TICKETS_KEY_TYPE`, the `uuid-keys` /
//! `ulid-keys` feature) and tickets and guests keyed by UUID or ULID (`TICKETS_PRIMARY_KEY_TYPE`,
//! the `uuid-ids` / `ulid-ids` feature), each on its own or both:
//! `cargo test --features sqlite,uuid-keys,uuid-ids --test string_keys`. The PHP twin's
//! `tickets.key_type` and `tickets.primary_key_type`.
//!
//! One comments setting keys both a comment's subject and its author, and a guest is stored as a
//! requester: a build whose two key types differ runs without the comments provider and guests
//! (the boot refuses both, see `the_two_key_types_must_agree_for_comments_and_guests`).

#![cfg(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
))]
#![allow(
    clippy::too_many_lines,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unused_async_trait_impl,
    missing_docs
)]

use std::sync::Arc;

use attributes_for_rust_laravel::AttributesServiceProvider;
use comments_for_rust_laravel::{Comment, CommentsServiceProvider};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use lifecycle_for_rust_laravel::LifecycleServiceProvider;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use serde_json::json;
use tickets_for_rust_laravel::data::{GuestData, ReplyData};
use tickets_for_rust_laravel::enums::{FieldType, LinkType};
use tickets_for_rust_laravel::models::TicketActivity;
use tickets_for_rust_laravel::{
    HostKey, ModelRef, RefKey, Ticket, TicketAssignee, TicketId, TicketParty, TicketProject, TicketsError, TicketsGate,
    TicketsServiceProvider, async_trait, host_key_type, primary_key_type, tickets,
};

laravel::db::migrations!(fn string_migrations = "tests/string_migrations");

/// A requester, assignee and agent keyed by this build's host key type.
#[model(table = "members", morph = "member")]
#[derive(laravel::auth::Authenticatable)]
pub struct Member {
    pub id: HostKey,
    #[default]
    #[auth(username)]
    pub name: String,
    pub email: Option<String>,
    #[default]
    pub is_agent: bool,
    #[serde(skip)]
    #[default]
    pub password: laravel::hash::PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<laravel::auth::RememberToken>,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl tickets_for_rust_laravel::SoftDeletable for Member {}

impl TicketParty for Member {}

impl TicketAssignee for Member {
    async fn is_eligible_ticket_assignee(&self, _ticket: &Ticket) -> laravel::Result<bool> {
        Ok(self.is_agent)
    }
}

/// A project keyed by this build's host key type.
#[model(table = "projects", morph = "project")]
pub struct Project {
    pub id: HostKey,
    #[default]
    pub name: String,
    #[default]
    pub key: String,
    pub created_at: Option<Timestamp>,
    pub updated_at: Option<Timestamp>,
}

impl tickets_for_rust_laravel::SoftDeletable for Project {}

impl TicketProject for Project {
    fn ticket_reference_prefix(&self) -> String {
        self.key.clone()
    }
}

/// Every ability for a member flagged `is_agent`.
struct Gate;

#[async_trait]
impl TicketsGate for Gate {
    async fn allows(&self, _ability: &str, user: &ModelRef) -> bool {
        let Some(id) = tickets_for_rust_laravel::parties::host_key(&user.id) else {
            return false;
        };
        user.kind == "member"
            && Member::query()
                .find(id)
                .await
                .ok()
                .flatten()
                .is_some_and(|member| member.is_agent)
    }
}

/// Whether the two key types agree: comments and guests run only then.
fn aligned() -> bool {
    host_key_type() == primary_key_type()
}

/// A key type other than `key_type`, for the mismatch checks.
fn other(key_type: &str) -> &'static str {
    if key_type == "bigint" { "uuid" } else { "bigint" }
}

fn configure(key_type: &str, primary_key_type: &str, comments: bool, extra: &[(&str, &str)]) -> ApplicationBuilder {
    let mut envs = vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
        ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
        ("TICKETS_ROUTES".to_owned(), "on".to_owned()),
        ("TICKETS_KEY_TYPE".to_owned(), key_type.to_owned()),
        ("TICKETS_PRIMARY_KEY_TYPE".to_owned(), primary_key_type.to_owned()),
        // The forwarded features: the dependencies store what tickets stores.
        (
            "LIFECYCLE_KEY_TYPE".to_owned(),
            lifecycle_for_rust_laravel::subject_key_type().to_owned(),
        ),
        (
            "LIFECYCLE_ACTOR_KEY_TYPE".to_owned(),
            lifecycle_for_rust_laravel::actor_key_type().to_owned(),
        ),
        (
            "ATTRIBUTES_KEY_TYPE".to_owned(),
            attributes_for_rust_laravel::host_key_type().to_owned(),
        ),
        (
            "COMMENTS_KEY_TYPE".to_owned(),
            comments_for_rust_laravel::host_key_type().to_owned(),
        ),
    ];
    if !aligned() {
        envs.push(("TICKETS_GUESTS".to_owned(), "off".to_owned()));
    }
    envs.extend(
        extra
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned())),
    );
    testing_for_rust_laravel::app::configure(
        env!("CARGO_MANIFEST_DIR"),
        MediaLibraryServiceProvider::default()
            .model::<Ticket>()
            .model::<Comment>(),
    )
    .with_providers(move |providers| {
        if comments {
            providers.add(CommentsServiceProvider);
        }
        providers.add(LifecycleServiceProvider::new().subject::<Ticket>());
        providers.add(AttributesServiceProvider::new());
        providers.add(query_builder_for_rust_laravel::QueryBuilderServiceProvider);
        providers.add(
            TicketsServiceProvider::new()
                .api::<Member>()
                .requester::<Member>("member")
                .assignable::<Member>("member")
                .project::<Project>("project"),
        );
    })
    .with_auth(|auth, _| {
        auth.session::<laravel::model::Users<Member>>();
    })
    .with_envs(envs)
    .with_migrations(string_migrations())
    .with_services(|app| {
        app.instance_as(Arc::new(Gate) as Arc<dyn TicketsGate>);
    })
    .refresh_database()
}

fn keyed() -> Application {
    configure(host_key_type(), primary_key_type(), aligned(), &[]).create()
}

async fn member(name: &str, agent: bool) -> laravel::Result<Member> {
    create!(Member {
        name: name,
        email: Some(format!("{}@example.com", name.to_lowercase())),
        is_agent: agent,
    })
    .await
}

fn r<M: laravel::model::Model<Key = HostKey>>(model: &M) -> ModelRef {
    ModelRef::of(model)
}

/// `id` spelled the way this build stores ticket keys.
fn assert_ticket_id(id: TicketId) {
    let text = id.to_string();
    match primary_key_type() {
        "uuid" => assert_eq!((text.len(), text.to_lowercase()), (36, text.clone()), "{text}"),
        "ulid" => assert_eq!((text.len(), text.to_lowercase()), (26, text.clone()), "{text}"),
        _ => assert!(text.parse::<i64>().is_ok_and(|id| id > 0), "{text}"),
    }
}

#[laravel::test(app = keyed)]
async fn the_api_runs_on_the_build_key_types(app: Application) -> laravel::Result<()> {
    let start: Timestamp = "2027-01-04T09:00:00Z".parse()?;
    app.travel_to(start);
    let (ada, grace, cy) = (
        member("Ada", false).await?,
        member("Grace", true).await?,
        member("Cy", true).await?,
    );
    assert_eq!(matches!(r(&ada).id, RefKey::String(_)), host_key_type() != "bigint");
    let acme = create!(Project {
        name: "Acme",
        key: "SUP",
    })
    .await?;

    // A category points at its project and default assignee by their host keys.
    let hardware = tickets()
        .categories()
        .make("Hardware")
        .project(Some(r(&acme)))
        .defaults(None, Some(r(&grace)), None)
        .create()
        .await?;
    assert_eq!(
        (hardware.project(), hardware.default_assignee()),
        (Some(r(&acme)), Some(r(&grace)))
    );
    let serial = tickets()
        .fields()
        .make("serial", FieldType::Text)
        .project(Some(r(&acme)))
        .define()
        .await?;
    assert_eq!(serial.project(), Some(r(&acme)));

    // The ticket is keyed by a ticket key; requester, assignee and project are host keys, and so
    // are the lifecycle actor and the activity actor.
    let ticket = tickets()
        .project(r(&acme))
        .make()
        .subject("Printer jam")
        .requester(r(&ada))
        .category(Some(hardware.id))
        .tags(["printer"])
        .watchers([r(&cy)])
        .by(Some(r(&grace)))
        .create()
        .await?;
    assert_ticket_id(ticket.id);
    assert!(ticket.reference.starts_with("SUP-"), "{}", ticket.reference);
    assert_eq!((ticket.requester(), ticket.project()), (r(&ada), Some(r(&acme))));
    assert_eq!(
        Ticket::find(ticket.id).await?.map(|row| row.reference),
        Some(ticket.reference.clone())
    );
    assert_eq!(
        tickets().find(&ticket.reference, false).await?.map(|row| row.id),
        Some(ticket.id)
    );
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.assign(r(&cy)).await?;
    assert_eq!(handle.ticket().assignee(), Some(r(&cy)));
    handle.start().await?;
    assert_eq!(handle.status().await?.value(), "in_progress");
    let entries: Vec<TicketActivity> = handle.activity(true).await?;
    assert!(entries.iter().all(|entry| entry.ticket_id == ticket.id));
    assert!(entries.iter().any(|entry| entry.actor() == Some(r(&grace))));
    assert!(handle.watchers().has(&r(&cy)).await);
    assert_eq!(
        handle
            .watchers()
            .all()
            .await?
            .iter()
            .map(tickets_for_rust_laravel::models::TicketWatcher::watcher)
            .filter(|watcher| *watcher == r(&cy))
            .count(),
        1
    );
    assert_eq!(handle.tags().all().await?.len(), 1);
    handle.fields().set("serial", "SN-1").await?;
    assert_eq!(handle.fields().get("serial").await?, Some(json!("SN-1")));

    // Visibility: the requester's and the watcher's branches compare host keys.
    let visible = tickets().visible_to(&r(&ada)).await.get().await?;
    assert_eq!(visible.iter().map(|row| row.id).collect::<Vec<_>>(), vec![ticket.id]);
    assert_eq!(ada.requested_tickets().get().await?.len(), 1);
    assert_eq!(cy.assigned_tickets().get().await?.len(), 1);
    assert_eq!(cy.watched_tickets().get().await?.len(), 1);
    assert_eq!(acme.tickets().get().await?.len(), 1);
    assert_eq!(acme.ticket_categories().get().await?.len(), 1);
    assert_eq!(acme.ticket_fields().get().await?.len(), 1);

    // Links and their creator.
    let other = tickets()
        .project(r(&acme))
        .make()
        .subject("Toner")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let link = handle.links().add(&other, LinkType::Blocks).await?;
    assert_eq!((link.ticket_id, link.related_ticket_id), (ticket.id, other.id));
    assert_eq!(link.created_by(), Some(r(&grace)));
    assert_eq!(handle.links().all().await?.len(), 1);

    // The due sweep and the orphan prune page by the ticket key.
    handle.due(Some(start + SignedDuration::from_hours(1))).await?;
    app.travel_to(start + SignedDuration::from_hours(2));
    assert_eq!(tickets().sweep().await?.overdue, 1);
    tickets().fields().delete(&serial).await?;
    assert_eq!(tickets().fields().prune(true, 1).await?, 1);

    if aligned() {
        // The conversation: the ticket is the comments subject, the member its author.
        let reply = handle.reply(ReplyData::new("On it."), None).await?;
        assert_eq!(reply.actor_type.as_deref(), Some("member"));
        handle.note(ReplyData::new("Internal.")).await?;
        assert_eq!(handle.thread(true).await?.len(), 2);

        // A merge carries the conversation and the watchers over.
        let mut merged = tickets().for_ticket(&other).by(Some(r(&grace)));
        let result = merged.merge_into(handle.ticket(), None).await?;
        assert_eq!(result.target.id, ticket.id);
        assert_eq!(merged.ticket().merged_into_id, Some(ticket.id));

        // Guests: keyed like a ticket, stored as the requester, holding a guest link.
        let guest_ticket = tickets()
            .make()
            .subject("No account")
            .guest(GuestData::new([
                ("name", json!("Gus")),
                ("email", json!("gus@example.test")),
            ]))
            .as_system()
            .create()
            .await?;
        assert_eq!(guest_ticket.requester_type, "ticket_guest");
        let gus = tickets()
            .guests()
            .find(&GuestData::new([("email", json!("gus@example.test"))]))
            .await?
            .expect("the guest");
        assert_eq!(guest_ticket.requester().id.to_string(), gus.id.to_string());
        let url = tickets().guests().link_for(&guest_ticket, Some(&gus)).await?;
        assert!(url.contains(&format!("guest={}", gus.id)), "{url}");
        let path = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
        let path = &path[path.find('/').unwrap_or(0)..];
        app.get(path).await.assert_ok();
        assert_eq!(tickets().guests().convert(&gus, r(&ada)).await?, 1);
        let converted = Ticket::find(guest_ticket.id).await?.expect("kept");
        assert_eq!(converted.requester(), r(&ada));
    }
    Ok(())
}

#[laravel::test(app = keyed)]
async fn a_key_of_another_type_is_refused_with_the_package_error(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (ada, grace) = (member("Ada", false).await?, member("Grace", true).await?);
    let stranger = if host_key_type() == "bigint" {
        ModelRef::new("member", "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192")
    } else {
        ModelRef::new("member", 5)
    };
    let refused = tickets()
        .make()
        .subject("Who?")
        .requester(stranger.clone())
        .as_system()
        .create()
        .await;
    assert!(matches!(refused, Err(TicketsError::UnknownAlias { .. })), "{refused:?}");
    let ticket = tickets()
        .make()
        .subject("Mine")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    assert!(matches!(
        handle.assign(stranger.clone()).await,
        Err(TicketsError::InvalidAssignee { .. })
    ));
    // An actor of another key type can't be stored on the timeline.
    let mut acted = tickets().for_ticket(&ticket).by(Some(stranger.clone()));
    let Err(error) = acted.prioritize("urgent").await else {
        panic!("a {} actor key was accepted", other(host_key_type()));
    };
    assert!(matches!(error, TicketsError::InvalidConfiguration(_)), "{error:?}");
    assert!(error.to_string().contains("tickets.key_type"), "{error}");
    // A non-canonical spelling of a stored key is another key.
    if host_key_type() == "uuid" {
        let shouted = ModelRef::new("member", ada.id.to_string().to_uppercase());
        assert!(tickets().visible_to(&shouted).await.get().await?.is_empty());
    }
    if host_key_type() == "ulid" {
        let lower = ModelRef::new("member", ada.id.to_string().to_lowercase());
        assert_eq!(tickets().visible_to(&lower).await.get().await?.len(), 1);
    }
    Ok(())
}

async fn boot_error(key_type: &str, primary_key_type: &str, comments: bool, extra: &[(&str, &str)]) -> String {
    configure(key_type, primary_key_type, comments, extra)
        .create()
        .boot()
        .await
        .err()
        .map_or_default(|error| error.to_string())
}

#[laravel::test]
async fn the_boot_stops_on_a_key_type_this_build_does_not_store() {
    let error = boot_error(other(host_key_type()), primary_key_type(), aligned(), &[]).await;
    assert!(error.contains("tickets.key_type"), "{error}");
    assert!(error.contains("uuid-keys"), "{error}");
    let error = boot_error(host_key_type(), other(primary_key_type()), aligned(), &[]).await;
    assert!(error.contains("tickets.primary_key_type"), "{error}");
    assert!(error.contains("uuid-ids"), "{error}");
    let error = boot_error(
        host_key_type(),
        primary_key_type(),
        aligned(),
        &[("TICKETS_KEY_TYPE", "snowflake")],
    )
    .await;
    assert!(error.contains("bigint, uuid, ulid"), "{error}");
    let fine = boot_error(host_key_type(), primary_key_type(), aligned(), &[]).await;
    assert!(fine.is_empty(), "{fine}");
}

#[laravel::test]
async fn the_two_key_types_must_agree_for_comments_and_guests() {
    let with_comments = boot_error(host_key_type(), primary_key_type(), true, &[]).await;
    let with_guests = boot_error(host_key_type(), primary_key_type(), false, &[("TICKETS_GUESTS", "on")]).await;
    if aligned() {
        assert!(with_comments.is_empty(), "{with_comments}");
        assert!(with_guests.is_empty(), "{with_guests}");
        return;
    }
    for key in ["tickets.key_type", "tickets.primary_key_type", "comments.key_type"] {
        assert!(with_comments.contains(key), "{with_comments}");
    }
    for key in ["tickets.key_type", "tickets.primary_key_type", "TICKETS_GUESTS"] {
        assert!(with_guests.contains(key), "{with_guests}");
    }
    let without = boot_error(host_key_type(), primary_key_type(), false, &[]).await;
    assert!(without.is_empty(), "{without}");
}

/// ULID keys are bound and stored lower case, as PHP's `HasUlids` writes them: the ticket's own
/// key and every host key on it.
#[cfg(any(feature = "ulid-keys", feature = "ulid-ids"))]
#[laravel::test(app = keyed)]
async fn ulid_keys_are_stored_lower_case(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (ada, grace) = (member("Ada", false).await?, member("Grace", true).await?);
    let acme = create!(Project {
        name: "Acme",
        key: "SUP",
    })
    .await?;
    let ticket = tickets()
        .project(r(&acme))
        .make()
        .subject("Printer jam")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .assign(r(&grace))
        .await?;
    let mut columns: Vec<(&str, &str)> = Vec::new();
    if primary_key_type() == "ulid" {
        columns.extend([("tickets", "id"), ("ticket_activities", "ticket_id")]);
    }
    if host_key_type() == "ulid" {
        columns.extend([
            ("members", "id"),
            ("tickets", "requester_id"),
            ("tickets", "assignee_id"),
            ("tickets", "project_id"),
            ("ticket_activities", "actor_id"),
        ]);
    }
    for (table, column) in columns {
        let stored: Vec<Option<String>> = laravel::db::table(table).select([column]).pluck(column).await?;
        let stored: Vec<String> = stored.into_iter().flatten().collect();
        assert!(!stored.is_empty(), "{table}.{column}");
        for key in stored {
            assert_eq!((key.len(), key.to_lowercase()), (26, key.clone()), "{table}.{column}");
        }
    }
    Ok(())
}

#[cfg(feature = "ulid-ids")]
mod lower_case_ulids {
    //! PHP's `HasUlids` stores ULIDs lower case, and so does this build: a keyset walk over
    //! lower-case rows moves past its cursor and reaches every row. The "did not move past" guard
    //! stays for upper-case rows an earlier build left (store them lower case once).

    use laravel::db::{self, col};

    use super::*;

    /// Drops the rows pointing at `ticket` by a foreign key, as the PHP-written fixtures had none.
    async fn forget_children(ticket: &Ticket) -> laravel::Result<()> {
        for table in ["ticket_activities", "ticket_watchers", "ticket_tag"] {
            db::table(table).filter(col("ticket_id").eq(ticket.id)).delete().await?;
        }
        Ok(())
    }

    #[laravel::test(app = keyed)]
    async fn the_due_sweep_over_lower_case_ulids_reaches_every_ticket(app: Application) -> laravel::Result<()> {
        let start: Timestamp = "2027-01-04T09:00:00Z".parse()?;
        app.travel_to(start);
        let ada = member("Ada", false).await?;
        let mut keys = Vec::new();
        for subject in ["One", "Two"] {
            let ticket = tickets()
                .make()
                .subject(subject)
                .requester(r(&ada))
                .as_system()
                .create()
                .await?;
            tickets()
                .for_ticket(&ticket)
                .as_system()
                .due(Some(start + SignedDuration::from_hours(1)))
                .await?;
            forget_children(&ticket).await?;
            keys.push(ticket.id);
        }
        app.travel_to(start + SignedDuration::from_hours(2));
        let manager = tickets();
        let walk = manager.sweep();
        tokio::time::timeout(std::time::Duration::from_secs(30), walk)
            .await
            .expect("the walk ends")?;
        for key in keys {
            let ticket = Ticket::find(key).await?.expect("the ticket");
            assert!(ticket.overdue_notified_at.is_some(), "{key}");
        }
        Ok(())
    }

    #[laravel::test(app = keyed)]
    async fn the_orphan_prune_over_lower_case_ulids_reaches_every_ticket(app: Application) -> laravel::Result<()> {
        let _ = &app;
        let ada = member("Ada", false).await?;
        let serial = tickets().fields().make("serial", FieldType::Text).define().await?;
        for subject in ["One", "Two"] {
            let ticket = tickets()
                .make()
                .subject(subject)
                .requester(r(&ada))
                .fields([("serial", json!("SN-1"))])
                .as_system()
                .create()
                .await?;
            forget_children(&ticket).await?;
        }
        tickets().fields().delete(&serial).await?;
        let fields = tickets().fields();
        let walk = fields.prune(true, 1);
        let pruned = tokio::time::timeout(std::time::Duration::from_secs(30), walk)
            .await
            .expect("the walk ends")?;
        assert_eq!(pruned, 2);
        Ok(())
    }
}
