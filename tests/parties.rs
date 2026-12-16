//! Host parties: the trait defaults, a separate watcher list and the alias helpers. The alias
//! registry is process-wide, so this file holds one application only.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(missing_docs)]

mod common;

use laravel::model::model;
use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::json;
use tickets_for_rust_laravel::data::GuestData;
use tickets_for_rust_laravel::parties::{self, Kind};
use tickets_for_rust_laravel::{TicketAssignee, TicketParty, TicketsError, tickets};

use common::{User, r};

/// A team-like assignee that keeps every trait default (it names itself by its `name` column).
#[model(table = "teams", morph = "Squad")]
pub struct Squad {
    pub id: i64,
    pub name: String,
    pub created_at: Option<laravel::time::Timestamp>,
    pub updated_at: Option<laravel::time::Timestamp>,
}

impl package_toolkit_for_rust_laravel::database::SoftDeletable for Squad {}

impl TicketParty for Squad {}

impl TicketAssignee for Squad {}

fn custom() -> Application {
    let tickets = common::provider()
        .assignable::<Squad>("squad")
        .watchable::<User>("member");
    common::bare_with(common::environment(&[("TICKETS_ROUTES", "on")]), tickets)
        .refresh_database()
        .create()
}

#[laravel::test(app = custom)]
async fn trait_defaults_and_a_watcher_list_apply(app: Application) -> laravel::Result<()> {
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let squad = laravel::model::create!(Squad { name: "Night shift" }).await?;
    assert_eq!(squad.ticket_display_name().as_deref(), Some("Night shift"));
    assert_eq!(squad.ticket_assignee_name(), "Night shift");
    assert!(squad.ticket_mail_address().is_none());
    assert!(squad.can_be_agent());
    assert_eq!(squad.ticket_notifiables().await?, vec![r(&squad)]);

    let ticket = tickets()
        .make()
        .subject("Night job")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    // A squad that could sign in must hold the agent ability to be assigned.
    assert!(!squad.is_eligible_ticket_assignee(&ticket).await?);
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    let refused = handle.assign(r(&squad)).await.map(|_| ());
    assert!(
        matches!(
            &refused,
            Err(TicketsError::InvalidAssignee {
                key_message: "assignee.ineligible",
                ..
            })
        ),
        "{refused:?}"
    );

    assert_eq!(
        parties::alias_for(Kind::Watchables, &r(&ada)).as_deref(),
        Some("member")
    );
    assert_eq!(
        parties::alias_for(Kind::Assignables, &r(&squad)).as_deref(),
        Some("squad")
    );
    assert_eq!(parties::person_alias(&r(&squad)).as_deref(), Some("squad"));
    assert_eq!(parties::display_name(&r(&squad)).await.as_deref(), Some("Night shift"));
    assert_eq!(parties::display_name(&r(&ada)).await.as_deref(), Some("Ada"));
    assert!(parties::display_name(&ModelRef::new("Squad", 999)).await.is_none());
    assert_eq!(parties::basename(&ModelRef::new("App\\Models\\User", 1)), "User");
    assert!(parties::can_be_agent(&ModelRef::new("Admin", 1)).await);
    assert!(!parties::can_be_agent(&ModelRef::new("ticket_guest", 1)).await);
    assert!(parties::can_be_agent(&r(&grace)).await);
    assert!(parties::is_alias("member") && !parties::is_alias("Bad Alias"));
    assert_eq!(parties::int_key(&RefKey::String("42".into())), Some(42));
    assert_eq!(parties::int_key(&RefKey::String("4x".into())), None);
    assert_eq!(parties::int_key(&RefKey::String(String::new())), None);
    assert_eq!(parties::int_key(&RefKey::Int(7)), Some(7));
    // Only the canonical spelling names a row: one row never answers to many keys.
    for spelling in ["05", "+5", " 5", "-5"] {
        assert_eq!(parties::int_key(&RefKey::String(spelling.into())), None, "{spelling}");
    }
    assert_eq!(Kind::Watchables.as_str(), "watchables");

    // Watchers come from the separate list only.
    handle.watchers().add(r(&ada)).await?;
    let guest = tickets()
        .guests()
        .resolve(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .await?;
    handle.watchers().add(r(&guest)).await?;
    // The action takes any model (as the PHP action does); the API holds to the watcher list.
    handle.watchers().add(r(&squad)).await?;
    let base = format!("/api/tickets/{}/watchers", ticket.reference);
    let squad_watcher = app
        .post(&base)
        .header("accept", "application/json")
        .json(json!({"watcher": {"type": "squad", "id": squad.id}}))
        .acting_as(&grace)
        .await;
    assert_eq!(squad_watcher.status().as_u16(), 422, "{}", squad_watcher.text());
    let member = app
        .post(&base)
        .header("accept", "application/json")
        .json(json!({"watcher": {"type": "member", "id": grace.id}}))
        .acting_as(&grace)
        .await;
    assert_eq!(member.status().as_u16(), 201, "{}", member.text());
    Ok(())
}

/// A trashed host row reads as gone wherever PHP loads it through `morphTo` or `query()`, which
/// the `SoftDeletes` scope narrows: no display name, a null person in the resources, and a
/// category's trashed default assignee gives way to the nearest ancestor's.
#[laravel::test(app = custom)]
async fn trashed_hosts_read_as_gone(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let cy = common::user("Cy", true).await?;
    let hardware = tickets()
        .categories()
        .make("Hardware")
        .defaults(None, Some(r(&cy)), None)
        .create()
        .await?;
    let printers = tickets()
        .categories()
        .make("Printers")
        .under(Some(hardware.id))
        .defaults(None, Some(r(&grace)), None)
        .create()
        .await?;
    let viewer = tickets_for_rust_laravel::resources::Viewer::user(r(&cy)).await;
    assert_eq!(parties::display_name(&r(&grace)).await.as_deref(), Some("Grace"));
    assert_ne!(
        tickets_for_rust_laravel::resources::person(Some(&r(&grace)), &viewer, true).await,
        serde_json::Value::Null
    );

    common::trash(&grace).await?;
    assert_eq!(parties::display_name(&r(&grace)).await, None);
    assert_eq!(
        tickets_for_rust_laravel::resources::person(Some(&r(&grace)), &viewer, true).await,
        serde_json::Value::Null
    );
    let ticket = tickets()
        .make()
        .subject("Paper jam")
        .requester(r(&ada))
        .category(Some(printers.id))
        .by(Some(r(&ada)))
        .create()
        .await?;
    assert_eq!(ticket.assignee(), Some(r(&cy)));
    Ok(())
}
