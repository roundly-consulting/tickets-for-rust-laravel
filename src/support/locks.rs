//! Row locks: the lock-first `ticket_sequences` row (the PHP `LockedRow::mutex`), the named
//! advisory rows and the ticket row lock (the PHP `TicketLocker`).
//!
//! The lock order is: advisory row, then ticket rows (key order), then package rows.

use std::sync::{Arc, Mutex};

use laravel::db::{self, Values};
use laravel::model::Model;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketSequence};

/// The advisory row serialising category writes.
pub(crate) const CATEGORIES: &str = "lock:categories";
/// The advisory row serialising tag writes.
pub(crate) const TAGS: &str = "lock:tags";
/// The advisory row serialising field-definition writes.
pub(crate) const FIELDS: &str = "lock:fields";
/// The advisory row serialising link writes.
pub(crate) const LINKS: &str = "lock:links";

/// The `ticket_sequences` row of `scope`, created when missing, locked `FOR UPDATE` until the
/// transaction ends.
///
/// A missing row is never read with a locking statement first: on MySQL that takes a gap lock,
/// and two racers' inserts then deadlock. It is upserted instead (the PHP `LockedRow` on MySQL),
/// which waits for a racer's uncommitted insert rather than failing, and no savepoint is used, so
/// a deadlock still reaches the transaction's retry untouched.
pub(crate) async fn mutex(scope: &str) -> Result<TicketSequence, TicketsError> {
    let locked = || {
        TicketSequence::query()
            .filter(TicketSequence::scope.eq(scope.to_owned()))
            .lock_for_update()
            .first()
    };
    let exists = TicketSequence::query()
        .filter(TicketSequence::scope.eq(scope.to_owned()))
        .exists()
        .await?;
    if !exists {
        let now = crate::support::dates::now();
        let values = Values::new()
            .set("scope", scope.to_owned())
            .set("next_number", 1_i64)
            .set("created_at", now)
            .set("updated_at", now);
        let table = <TicketSequence as Model>::META.table;
        db::table(table).upsert([values], ["scope"], ["scope"]).await?;
    }
    Box::pin(locked())
        .await?
        .ok_or_else(|| TicketsError::Framework(laravel::Error::msg("The ticket sequence row vanished.")))
}

/// Takes the named advisory lock (inside a transaction: held until it ends).
pub(crate) async fn advisory(name: &str) -> Result<(), TicketsError> {
    Box::pin(mutex(name)).await.map(|_| ())
}

/// Locks the ticket row `FOR UPDATE` and returns its stored state. A trashed ticket is refused
/// unless `allow_trashed`.
pub(crate) async fn ticket(id: crate::keys::TicketId, allow_trashed: bool) -> Result<Ticket, TicketsError> {
    let stored = Ticket::query()
        .filter(Ticket::id.eq(id))
        .lock_for_update()
        .first()
        .await?
        .ok_or_else(|| TicketsError::TicketNotFound {
            reference: id.to_string(),
        })?;
    if !allow_trashed && stored.trashed() {
        return Err(TicketsError::Trashed {
            reference: stored.reference,
        });
    }
    Ok(stored)
}

/// Locks several tickets in key order, so two actions locking the same pair queue instead of
/// deadlocking.
pub(crate) async fn tickets_in_order(ids: &[crate::keys::TicketId]) -> Result<Vec<Ticket>, TicketsError> {
    let mut sorted = ids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut locked = Vec::with_capacity(sorted.len());
    for id in sorted {
        locked.push(Box::pin(ticket(id, false)).await?);
    }
    Ok(locked)
}

/// Runs `work` in a transaction retried after a deadlock (3 attempts, the PHP
/// `TicketTransaction`). Inside an open transaction it nests (a savepoint). Its events reach
/// listeners in the PHP order ([`super::outbox`]).
///
/// When the data committed but an after-commit listener failed, the write stands: the failure is
/// reported and the result returned, so a client never retries (and duplicates) a committed write.
pub(crate) async fn transaction<T, F>(work: F) -> Result<T, TicketsError>
where
    F: AsyncFnOnce() -> Result<T, TicketsError> + Clone,
    T: Send + 'static,
{
    let slot: Arc<Mutex<Option<T>>> = Arc::default();
    let kept = Arc::clone(&slot);
    let outcome = db::transaction_with_attempts(3, async move |_tx| {
        let value = Box::pin(super::outbox::level(work()))
            .await
            .map_err(laravel::Error::from)?;
        if let Ok(mut slot) = kept.lock() {
            *slot = Some(value);
        }
        Ok(())
    })
    .await;
    let committed = || slot.lock().ok().and_then(|mut slot| slot.take());
    match outcome {
        Ok(()) => committed().ok_or_else(vanished),
        Err(error) if error.is::<db::AfterCommitError>() => {
            let value = committed().ok_or_else(vanished)?;
            laravel::report(error);
            Ok(value)
        }
        Err(error) => Err(TicketsError::lift(error)),
    }
}

fn vanished() -> TicketsError {
    TicketsError::Framework(laravel::Error::msg("The transaction's result vanished."))
}
