//! The activity timeline writer (the PHP `RecordActivityAction`).

use laravel::model::create;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use crate::config::TicketsConfig;
use crate::enums::{ActivityType, ActivityVisibility};
use crate::error::TicketsError;
use crate::models::{Ticket, TicketActivity};
use crate::parties::int_key;

/// Appends an entry to the ticket's timeline (nothing with `TICKETS_ACTIVITY` off).
pub(crate) async fn record(
    ticket: &Ticket,
    kind: ActivityType,
    actor: Option<&ModelRef>,
    properties: Map<String, Value>,
    system: bool,
    visibility: Option<ActivityVisibility>,
) -> Result<Option<TicketActivity>, TicketsError> {
    if !TicketsConfig::current().activity.0 {
        return Ok(None);
    }
    let properties = if properties.is_empty() {
        None
    } else {
        Some(Value::Object(properties))
    };
    let activity = create!(TicketActivity {
        ticket_id: ticket.id,
        kind: kind,
        actor_type: actor.map(|actor| actor.kind.clone()),
        actor_id: actor.and_then(|actor| int_key(&actor.id)),
        is_system: system,
        visibility: visibility.unwrap_or_else(|| kind.default_visibility()),
        properties: properties,
        occurred_at: super::dates::now(),
    })
    .await?;
    Ok(Some(activity))
}

/// `{type, id}` of a host reference, as the activity properties store it.
pub(crate) fn reference(reference: &ModelRef) -> Value {
    let id = int_key(&reference.id).map_or(Value::Null, Value::from);
    serde_json::json!({"type": reference.kind, "id": id})
}

/// A properties map from pairs, dropping `null` values (the PHP `array_filter`).
pub(crate) fn filtered<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs
        .into_iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| (key.to_owned(), value))
        .collect()
}

/// A properties map from pairs.
pub(crate) fn props<const N: usize>(pairs: [(&str, Value); N]) -> Map<String, Value> {
    pairs.into_iter().map(|(key, value)| (key.to_owned(), value)).collect()
}
