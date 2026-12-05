//! Changes a ticket's requester.

use laravel::db;
use laravel::model::{Model, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::Requester;
use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketRequesterChanged;
use crate::models::{Ticket, TicketGuest, TicketWatcher};
use crate::parties::int_key;
use crate::support::{access, activity, actor, locks, outbox};

use super::create_ticket::requester_ref;

/// Changes a ticket's requester (the PHP `ChangeRequesterAction`): the former one stops
/// watching automatically, and a former guest's links die.
#[derive(Debug, Clone, Copy, Default)]
pub struct ChangeRequester;

impl ChangeRequester {
    /// Changes the requester.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] for invalid guest fields (keyed `guest.<name>`).
    pub async fn execute(
        &self,
        ticket: Ticket,
        requester: Requester,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            Box::pin(store(&mut ticket, &requester, by.as_ref(), system)).await?;
            Ok(ticket)
        })
        .await
    }
}

/// Changes the requester inside the caller's transaction.
pub(crate) async fn store(
    ticket: &mut Ticket,
    requester: &Requester,
    by: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    let to = Box::pin(requester_ref(requester)).await?;
    let to_id = int_key(&to.id).unwrap_or_default();
    let from = ticket.requester();
    if from.kind == to.kind && ticket.requester_id == to_id {
        return Ok(());
    }
    update!(ticket {
        requester_type: to.kind.clone(),
        requester_id: to_id,
    })
    .await?;
    activity::record(
        ticket,
        ActivityType::RequesterChanged,
        by,
        activity::props([("from", activity::reference(&from)), ("to", activity::reference(&to))]),
        system,
        None,
    )
    .await?;
    if let Some(from_id) = int_key(&from.id) {
        db::table(<TicketWatcher as Model>::META.table)
            .filter(db::col("ticket_id").eq(ticket.id))
            .filter(db::col("watcher_type").eq(from.kind.clone()))
            .filter(db::col("watcher_id").eq(from_id))
            .filter(db::col("auto").eq(true))
            .delete()
            .await?;
    }
    if from.kind == <TicketGuest as Model>::META.morph {
        Box::pin(access::bump(ticket, by, system)).await?;
    }
    outbox::record(TicketRequesterChanged {
        ticket: ticket.clone(),
        requester: to,
        actor: by.cloned(),
    })
    .await?;
    Ok(())
}
