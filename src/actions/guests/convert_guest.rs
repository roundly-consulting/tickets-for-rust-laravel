//! Turns a guest into a user.

use laravel::db::{self, Values};
use laravel::model::{Model, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::{GuestConverted, TicketRequesterChanged};
use crate::keys;
use crate::models::{Ticket, TicketGuest, TicketWatcher};
use crate::support::{activity, actor, guests, locks, outbox};

/// Moves a guest's tickets and watches to a user and deletes the guest (the PHP
/// `ConvertGuestAction`); returns how many tickets moved.
#[derive(Debug, Clone, Copy, Default)]
pub struct ConvertGuest;

impl ConvertGuest {
    /// Converts the guest.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidAssignee`] for a user reference whose key isn't a canonical host key, or a
    /// database error.
    pub async fn execute(&self, guest: TicketGuest, user: ModelRef, by: Option<ModelRef>) -> Result<u64, TicketsError> {
        let by = actor::resolve(by, false);
        let user_id = keys::host(&user.id).ok_or_else(|| TicketsError::InvalidAssignee {
            key_message: "assignee.not_an_assignee",
            class: crate::parties::basename(&user),
        })?;
        locks::transaction(async move || {
            let morph = <TicketGuest as Model>::META.morph;
            let from = json!({"type": morph, "id": keys::ticket_json(&guest.id)});
            // A guest's key as the requester and watcher columns hold it (the boot keeps guests
            // out of a build whose two key types differ).
            let guest_id = keys::guest_host(&guest.id).ok_or_else(|| TicketsError::InvalidAssignee {
                key_message: "assignee.not_an_assignee",
                class: crate::parties::basename(&user),
            })?;
            let to = activity::reference(&user);
            let tickets = Ticket::query()
                .filter(Ticket::requester_type.eq(morph.to_owned()))
                .filter(Ticket::requester_id.eq(guest_id))
                .order_by(Ticket::id.asc())
                .lock_for_update()
                .get()
                .await?;
            let count = tickets.len() as u64;
            for mut ticket in tickets {
                update!(ticket {
                    requester_type: user.kind.clone(),
                    requester_id: user_id,
                })
                .await?;
                activity::record(
                    &ticket,
                    ActivityType::RequesterChanged,
                    by.as_ref(),
                    activity::props([("from", from.clone()), ("to", to.clone()), ("converted", json!(true))]),
                    false,
                    None,
                )
                .await?;
                outbox::record(TicketRequesterChanged {
                    ticket,
                    requester: user.clone(),
                    actor: by.clone(),
                })
                .await?;
            }
            Box::pin(move_watches(guest_id, &user, user_id)).await?;
            let identifying: Vec<String> = guests::fields()?
                .values()
                .filter(|field| field.identifying)
                .map(|field| field.name.clone())
                .collect();
            if !identifying.is_empty() {
                Box::pin(guests::attributes(&guest))
                    .await?
                    .forget_with(identifying, true)
                    .await?;
            }
            let mut deleted = guest.clone();
            update!(deleted {
                deleted_at: Some(crate::support::dates::now())
            })
            .await?;
            outbox::record(GuestConverted {
                guest: deleted,
                user: user.clone(),
                tickets: count,
                actor: by.clone(),
            })
            .await?;
            Ok(count)
        })
        .await
    }
}

/// Inserts the user's watch unless it exists, then drops the guest's (never check-then-repoint:
/// another session may add the user meanwhile).
async fn move_watches(guest_id: keys::HostKey, user: &ModelRef, user_id: keys::HostKey) -> Result<(), TicketsError> {
    let watches = TicketWatcher::query()
        .filter(TicketWatcher::watcher_type.eq(<TicketGuest as Model>::META.morph.to_owned()))
        .filter(TicketWatcher::watcher_id.eq(guest_id))
        .lock_for_update()
        .get()
        .await?;
    let table = <TicketWatcher as Model>::META.table;
    for watch in watches {
        let exists = TicketWatcher::query()
            .filter(TicketWatcher::ticket_id.eq(watch.ticket_id))
            .filter(TicketWatcher::watcher_type.eq(user.kind.clone()))
            .filter(TicketWatcher::watcher_id.eq(user_id))
            .exists()
            .await?;
        if !exists {
            let values = Values::new()
                .set("ticket_id", watch.ticket_id)
                .set("watcher_type", user.kind.clone())
                .set("watcher_id", user_id)
                .set("auto", watch.auto)
                .set("created_at", watch.created_at);
            let inserted = Box::pin(db::transaction(async |_tx| db::table(table).insert(values).await)).await;
            if let Err(error) = inserted
                && !db::is_unique_violation(&error)
            {
                return Err(error.into());
            }
        }
        db::table(table).filter(db::col("id").eq(watch.id)).delete().await?;
    }
    Ok(())
}
