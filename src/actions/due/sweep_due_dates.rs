//! Flags overdue and due-soon tickets.

use laravel::db::{self, Values};
use laravel::model::Model;
use laravel::time::Timestamp;
use serde_json::json;

use crate::config::TicketsConfig;
use crate::data::SweepResult;
use crate::enums::{ActivityType, StatusCategory};
use crate::error::TicketsError;
use crate::events::{TicketDueSoon, TicketOverdue};
use crate::models::Ticket;
use crate::support::{activity, dates, locks, outbox};

const CHUNK: u64 = 200;

/// Flags tickets that became overdue or due soon (the PHP `SweepDueDatesAction`, run by
/// `tickets:sweep`), each once per due date.
#[derive(Debug, Clone, Copy, Default)]
pub struct SweepDueDates;

#[derive(Clone, Copy)]
enum Flag {
    Overdue,
    DueSoon,
}

impl Flag {
    const fn column(self) -> &'static str {
        match self {
            Self::Overdue => "overdue_notified_at",
            Self::DueSoon => "due_soon_notified_at",
        }
    }
}

impl SweepDueDates {
    /// Runs the sweep.
    ///
    /// # Errors
    ///
    /// A database error, a bad `TICKETS_DUE_SOON_WINDOW` / skip list, or a page that doesn't move
    /// past the walk's cursor (lower-case ULIDs a PHP host wrote: ULID keys must be stored upper
    /// case).
    pub async fn execute(&self) -> Result<SweepResult, TicketsError> {
        let now = dates::now();
        let overdue = Box::pin(sweep(Flag::Overdue, now, None)).await?;
        let due_soon = match TicketsConfig::current().due_soon()? {
            Some(window) => {
                let until = window.after(now).unwrap_or(laravel::time::Timestamp::MAX);
                Box::pin(sweep(Flag::DueSoon, now, Some(until))).await?
            }
            None => 0,
        };
        Ok(SweepResult { overdue, due_soon })
    }
}

async fn sweep(flag: Flag, now: Timestamp, until: Option<Timestamp>) -> Result<u64, TicketsError> {
    let skipped = TicketsConfig::current().due_skipped()?;
    let categories: Vec<StatusCategory> = StatusCategory::unresolved()
        .into_iter()
        .filter(|category| !skipped.contains(category))
        .collect();
    if categories.is_empty() {
        return Ok(0);
    }
    let states = crate::lifecycle::states_in(&categories);
    let mut flagged = 0;
    let mut after: Option<crate::keys::TicketId> = None;
    loop {
        let mut query = Ticket::query()
            .filter(Ticket::kept())
            .filter(Ticket::status.is_in(states.clone()));
        if let Some(after) = after {
            query = query.filter(Ticket::id.gt(after));
        }
        query = match (flag, until) {
            (Flag::Overdue, _) => query
                .filter(Ticket::due_at.lt(now))
                .filter(Ticket::overdue_notified_at.is_null()),
            (Flag::DueSoon, Some(until)) => query
                .filter(Ticket::due_at.ge(now))
                .filter(Ticket::due_at.le(until))
                .filter(Ticket::due_soon_notified_at.is_null()),
            (Flag::DueSoon, None) => return Ok(0),
        };
        let tickets = query.order_by(Ticket::id.asc()).limit(CHUNK).get().await?;
        let Some(last) = tickets.last() else {
            break;
        };
        crate::keys::advanced("tickets", after.as_ref(), tickets.iter().map(|ticket| &ticket.id))?;
        after = Some(last.id);
        for ticket in tickets {
            if Box::pin(raise(ticket, flag, now)).await? {
                flagged += 1;
            }
        }
    }
    Ok(flagged)
}

async fn raise(ticket: Ticket, flag: Flag, now: Timestamp) -> Result<bool, TicketsError> {
    locks::transaction(async move || {
        let mut ticket = ticket.clone();
        let Some(due_at) = ticket.due_at else {
            return Ok(false);
        };
        if !claim(&mut ticket, flag, due_at, now).await? {
            return Ok(false);
        }
        match flag {
            Flag::Overdue => {
                activity::record(
                    &ticket,
                    ActivityType::Overdue,
                    None,
                    activity::props([("due_at", json!(dates::iso(due_at)))]),
                    true,
                    None,
                )
                .await?;
                Box::pin(outbox::record(TicketOverdue { ticket, due_at })).await?;
            }
            Flag::DueSoon => Box::pin(outbox::record(TicketDueSoon { ticket, due_at })).await?,
        }
        Ok(true)
    })
    .await
}

/// Claims the flag (the PHP `DueFlags::claim`): only while unset, the due date unchanged, the
/// ticket live and unresolved, so two sweeps never both raise it.
async fn claim(ticket: &mut Ticket, flag: Flag, seen: Timestamp, now: Timestamp) -> Result<bool, TicketsError> {
    let states = crate::lifecycle::states_in(&StatusCategory::unresolved());
    let claimed = db::table(<Ticket as Model>::META.table)
        .filter(db::col("id").eq(ticket.id))
        .filter(db::col(flag.column()).is_null())
        .filter(db::col("due_at").eq(seen))
        .filter(db::col("deleted_at").is_null())
        .filter(db::col("status").is_in(states))
        .update(Values::new().set(flag.column(), now))
        .await?
        == 1;
    if claimed {
        match flag {
            Flag::Overdue => ticket.overdue_notified_at = Some(now),
            Flag::DueSoon => ticket.due_soon_notified_at = Some(now),
        }
    }
    Ok(claimed)
}
