//! What a status change does around the lifecycle (the PHP `OnTicketTransitioning` /
//! `OnTicketTransitioned` listeners and their traits).

use lifecycle_for_rust_laravel::TransitionKind;
use lifecycle_for_rust_laravel::events::{LifecycleTransitioned, LifecycleTransitioning};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::config::TicketsConfig;
use crate::enums::{ActivityType, StatusCategory};
use crate::error::TicketsError;
use crate::events::{TicketClosed, TicketReopened, TicketResolved, TicketStatusChanged};
use crate::lifecycle::category;
use crate::models::Ticket;
use crate::parties::int_key;

async fn ticket_of(subject: &ModelRef, lifecycle: &str) -> Result<Option<Ticket>, TicketsError> {
    if subject.kind != <Ticket as laravel::model::Model>::META.morph || lifecycle != "status" {
        return Ok(None);
    }
    let Some(id) = int_key(&subject.id) else {
        return Ok(None);
    };
    Ok(Ticket::query().find(id).await?)
}

/// Locks the conversation on close, unlocks it on leaving closed (or on the first state).
async fn sync_conversation_lock(ticket: &Ticket, from: Option<&str>, to: &str) -> Result<(), TicketsError> {
    let lock = Box::pin(crate::contracts::conversation_lock()).await;
    if category(Some(to)) == Some(StatusCategory::Closed) {
        return lock.lock(ticket).await;
    }
    if from.is_none() || category(from) == Some(StatusCategory::Closed) {
        return lock.unlock(ticket).await;
    }
    Ok(())
}

/// Revokes every guest link when the ticket closes (`TICKETS_GUESTS_REVOKE_ON_CLOSE`).
async fn revoke_guest_access_on_close(
    ticket: &mut Ticket,
    from: Option<&str>,
    to: &str,
    actor: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    if category(Some(to)) != Some(StatusCategory::Closed)
        || (from.is_some() && category(from) == Some(StatusCategory::Closed))
        || !TicketsConfig::current().guests_revoke_on_close.0
    {
        return Ok(());
    }
    Box::pin(super::access::bump(ticket, actor, system)).await.map(|_| ())
}

/// Before the state is written: the start guard, the deferred required fields, the activity
/// entry, the activity clock, the conversation lock and the guest links.
pub(crate) async fn transitioning(event: &LifecycleTransitioning) -> Result<(), TicketsError> {
    let Some(mut ticket) = Box::pin(ticket_of(&event.subject, &event.lifecycle)).await? else {
        return Ok(());
    };
    let from = event.from.as_deref();
    let to = event.to.as_str();
    // First, so a refused start writes nothing before the transaction rolls back.
    Box::pin(super::start::guard(&ticket, from, to)).await?;
    let context = super::context::current();
    let context_actor = context.as_ref().and_then(|context| context.actor.clone());
    let actor = event.actor.clone().or(context_actor);
    if super::fields::leaving(from, to) {
        let owed_by = if event.system { None } else { actor.as_ref() };
        Box::pin(super::fields::assert_required(&ticket, owed_by)).await?;
    }
    let automation = context
        .as_ref()
        .and_then(|context| context.automation)
        .map(|automation| json!(automation.as_str()));
    super::activity::record(
        &ticket,
        ActivityType::StatusChanged,
        actor.as_ref(),
        super::activity::filtered([
            ("transition", json!(event.transition)),
            ("from", from.map_or(Value::Null, |from| json!(from))),
            ("to", json!(to)),
            ("automation", automation.unwrap_or(Value::Null)),
        ]),
        event.system,
        None,
    )
    .await?;
    Box::pin(super::access::touch_activity(&mut ticket)).await?;
    Box::pin(sync_conversation_lock(&ticket, from, to)).await?;
    Box::pin(revoke_guest_access_on_close(
        &mut ticket,
        from,
        to,
        actor.as_ref(),
        event.system,
    ))
    .await
}

/// After the state is written: the status events (and, for a rollback or an adoption, what
/// `transitioning` would have done).
pub(crate) async fn transitioned(event: &LifecycleTransitioned) -> Result<(), TicketsError> {
    if event.kind == TransitionKind::Initial {
        return Ok(());
    }
    let Some(mut ticket) = Box::pin(ticket_of(&event.subject, &event.lifecycle)).await? else {
        return Ok(());
    };
    let from = event.from.as_deref();
    let to = event.to.as_str();
    if matches!(event.kind, TransitionKind::Rollback | TransitionKind::Adopted) {
        super::activity::record(
            &ticket,
            ActivityType::StatusChanged,
            event.actor.as_ref(),
            super::activity::filtered([
                ("transition", event.transition.clone().map_or(Value::Null, Value::from)),
                ("from", from.map_or(Value::Null, |from| json!(from))),
                ("to", json!(to)),
                ("kind", json!(event.kind.as_str())),
            ]),
            event.system,
            None,
        )
        .await?;
        Box::pin(sync_conversation_lock(&ticket, from, to)).await?;
        Box::pin(revoke_guest_access_on_close(
            &mut ticket,
            from,
            to,
            event.actor.as_ref(),
            event.system,
        ))
        .await?;
    }
    super::outbox::record(TicketStatusChanged {
        ticket: ticket.clone(),
        transition: event.transition.clone(),
        from: event.from.clone(),
        to: event.to.clone(),
        actor: event.actor.clone(),
        system: event.system,
    })
    .await?;
    let before = category(from);
    let after = category(Some(to));
    if after == before {
        return Ok(());
    }
    let actor = event.actor.clone();
    match after {
        Some(StatusCategory::Resolved) => Box::pin(super::outbox::record(TicketResolved { ticket, actor })).await?,
        Some(StatusCategory::Closed) => Box::pin(super::outbox::record(TicketClosed { ticket, actor })).await?,
        Some(after)
            if matches!(before, Some(StatusCategory::Resolved | StatusCategory::Closed)) && after.is_unresolved() =>
        {
            Box::pin(super::outbox::record(TicketReopened { ticket, actor })).await?;
        }
        _ => {}
    }
    Ok(())
}
