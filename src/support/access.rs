//! Guest access versions (the PHP `BumpGuestAccessAction`): bumping the version voids every
//! guest link minted before it.

use laravel::db::{self, Values};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::GuestAccessRevoked;
use crate::models::Ticket;

/// Bumps the ticket's guest access version; returns the new one.
pub(crate) async fn bump(ticket: &mut Ticket, actor: Option<&ModelRef>, system: bool) -> Result<i64, TicketsError> {
    let table = <Ticket as Model>::META.table;
    db::table(table)
        .filter(db::col("id").eq(ticket.id))
        .increment("guest_access_version", 1)
        .await?;
    let stored: Option<i64> = db::table(table)
        .filter(db::col("id").eq(ticket.id))
        .value("guest_access_version")
        .await?;
    let version = stored.unwrap_or(ticket.guest_access_version + 1);
    ticket.guest_access_version = version;
    super::activity::record(
        ticket,
        ActivityType::GuestAccessRevoked,
        actor,
        super::activity::props([("version", json!(version))]),
        system,
        None,
    )
    .await?;
    super::outbox::record(GuestAccessRevoked {
        ticket: ticket.clone(),
        version,
        actor: actor.cloned(),
    })
    .await?;
    Ok(version)
}

/// Stamps the ticket's last activity (a plain update: no model event, no `updated_at`).
pub(crate) async fn touch_activity(ticket: &mut Ticket) -> Result<(), TicketsError> {
    let now = super::dates::now();
    db::table(<Ticket as Model>::META.table)
        .filter(db::col("id").eq(ticket.id))
        .update(Values::new().set("last_activity_at", now))
        .await?;
    ticket.last_activity_at = Some(now);
    Ok(())
}
