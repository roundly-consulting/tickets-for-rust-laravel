//! Guest fields: reading a guest's display name and contact route, validating submitted
//! fields, and identity lookups (the PHP `GuestDirectory`, `GuestFields`, `GuestAccess`).

use attributes_for_rust_laravel::{Attribute, AttributeData, AttributeValue, Owner, OwnerAttributes};
use indexmap::IndexMap;
use laravel::model::Model;
use laravel::validation::{Rules, ValidationError};
use package_toolkit_for_rust_laravel::translation;
use serde_json::{Map, Value};

use crate::config::{GuestField, TicketsConfig};
use crate::error::{FieldErrors, TicketsError, message};
use crate::models::{Ticket, TicketGuest, TicketWatcher};
use crate::support::rules;

/// The configured guest fields, by name, in config order.
pub(crate) fn fields() -> Result<IndexMap<String, GuestField>, TicketsError> {
    Ok(TicketsConfig::current()
        .guest_field_set()?
        .into_iter()
        .map(|field| (field.name.clone(), field))
        .collect())
}

/// The attributes handle of a guest.
pub(crate) async fn attributes(guest: &TicketGuest) -> Result<OwnerAttributes, TicketsError> {
    Ok(Box::pin(OwnerAttributes::resolve(Owner::new(guest))).await?)
}

/// A stored guest value as JSON (`null` when absent).
pub(crate) async fn value(guest: &TicketGuest, name: &str) -> Value {
    match Box::pin(attributes(guest)).await {
        Ok(handle) => handle.get(name).await.map_or(Value::Null, |value| value.to_json()),
        Err(_) => Value::Null,
    }
}

fn scalar_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(if *flag { "1".to_owned() } else { String::new() }),
        _ => None,
    }
}

/// The guest's display-field value.
pub(crate) async fn display_name(guest: &TicketGuest) -> Option<String> {
    let fields = fields().ok()?;
    let display = fields.values().find(|field| field.display)?;
    scalar_text(&Box::pin(value(guest, &display.name)).await)
}

/// The value of the field routed to `driver` (`mail`, `vonage`).
pub(crate) async fn route(guest: &TicketGuest, driver: &str) -> Option<String> {
    let fields = fields().ok()?;
    let field = fields.values().find(|field| field.route.as_deref() == Some(driver))?;
    scalar_text(&Box::pin(value(guest, &field.name)).await).filter(|text| !text.is_empty())
}

/// The guest's mail address (the field routed to `mail`).
pub(crate) async fn mail_address(guest: &TicketGuest) -> Option<String> {
    Box::pin(route(guest, "mail")).await
}

/// Every field's value of a guest, by name, in config order.
pub(crate) async fn all(guest: &TicketGuest) -> IndexMap<String, Value> {
    let mut values = IndexMap::new();
    if let Ok(fields) = fields() {
        for name in fields.keys() {
            values.insert(name.clone(), Box::pin(value(guest, name)).await);
        }
    }
    values
}

/// A guest field's name in messages: `tickets::validation.guest_fields.<name>`, else the name in
/// words.
pub(crate) fn label(field: &str) -> String {
    let key = format!("tickets::validation.guest_fields.{field}");
    if translation::has(&key) {
        let name = translation::trans(&key);
        if !name.is_empty() {
            return name;
        }
    }
    field.replace('_', " ")
}

/// The submitted fields, normalised and validated against their rules (errors keyed
/// `<prefix>.<name>`). Unknown keys are refused; unless `partial`, every configured field is
/// validated and (with `require_one_identifying`) one identifying field must be given.
pub(crate) async fn validated(
    submitted: &IndexMap<String, Value>,
    fields: &IndexMap<String, GuestField>,
    partial: bool,
    prefix: &str,
) -> Result<IndexMap<String, Value>, TicketsError> {
    let mut values = IndexMap::new();
    let mut errors = FieldErrors::new();
    for (name, value) in submitted {
        match fields.get(name) {
            Some(field) => {
                values.insert(name.clone(), field.normalise(value));
            }
            None => {
                errors
                    .entry(format!("{prefix}.{name}"))
                    .or_default()
                    .push(message("guest.unknown_field", &[("field", name)]));
            }
        }
    }
    if !errors.is_empty() {
        return Err(TicketsError::Validation(errors));
    }
    let mut checks = Rules::new();
    let mut input = Map::new();
    for (name, field) in fields {
        if partial && !values.contains_key(name) {
            continue;
        }
        let value = values.get(name).cloned().unwrap_or(Value::Null);
        let key = format!("{prefix}_{name}");
        let parsed = rules::parse(&field.rules, &value);
        checks = checks.field(key.clone(), parsed.rules).label(key.clone(), label(name));
        if parsed.nullable || !parsed.required {
            checks = checks.nullable(key.clone());
        }
        input.insert(key, value);
    }
    if let Err(error) = checks.validate(&input).await {
        return Err(match error {
            ValidationError::Invalid(found) => {
                let mut keyed = FieldErrors::new();
                for (key, messages) in found.errors() {
                    let name = key.strip_prefix(&format!("{prefix}_")).unwrap_or(key);
                    keyed.insert(format!("{prefix}.{name}"), messages.clone());
                }
                TicketsError::Validation(keyed)
            }
            ValidationError::Failed(error) => TicketsError::lift(error),
        });
    }
    if !partial && TicketsConfig::current().guests_require_one_identifying.0 {
        let given = fields
            .values()
            .any(|field| field.identifying && values.get(&field.name).is_some_and(|value| !value.is_null()));
        if let Some(first) = fields.values().find(|field| field.identifying)
            && !given
        {
            return Err(TicketsError::invalid(
                format!("{prefix}.{}", first.name),
                message("guest.identifying_required", &[]),
            ));
        }
    }
    Ok(values)
}

fn storage(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::Bool(flag) => Some(if *flag { "1" } else { "0" }.to_owned()),
        other => scalar_text(other),
    }
}

/// The guest (trashed included) whose live attribute row stores this identifying value.
pub(crate) async fn owner_of(
    field: &GuestField,
    value: &Value,
    locking: bool,
) -> Result<Option<TicketGuest>, TicketsError> {
    let Some(stored) = storage(value) else {
        return Ok(None);
    };
    let rows = Attribute::query()
        .filter(Attribute::owner_type.eq(<TicketGuest as Model>::META.morph.to_owned()))
        .filter(Attribute::name.eq(field.name.clone()))
        .filter(Attribute::is_encrypted.eq(false))
        .filter(Attribute::value.eq(stored))
        .filter(Attribute::deleted_at.is_null());
    let rows = if locking { rows.lock_for_update() } else { rows };
    let Some(owner) = rows.first().await?.and_then(|row| row.owner_id) else {
        return Ok(None);
    };
    let guests = TicketGuest::query().filter(TicketGuest::id.eq(owner));
    let guests = if locking { guests.lock_for_update() } else { guests };
    Ok(guests.first().await?)
}

/// The guest the first matching identifying field (config order) belongs to.
pub(crate) async fn matching(
    values: &IndexMap<String, Value>,
    fields: &IndexMap<String, GuestField>,
    locking: bool,
) -> Result<Option<TicketGuest>, TicketsError> {
    for (name, field) in fields {
        let Some(value) = values.get(name).filter(|value| !value.is_null()) else {
            continue;
        };
        if !field.identifying {
            continue;
        }
        if let Some(owner) = Box::pin(owner_of(field, value, locking)).await? {
            return Ok(Some(owner));
        }
    }
    Ok(None)
}

/// Whether the guest holds a different value of an identifying field the submission gives.
pub(crate) async fn conflicts(
    guest: &TicketGuest,
    values: &IndexMap<String, Value>,
    fields: &IndexMap<String, GuestField>,
) -> bool {
    for (name, field) in fields {
        let Some(given) = values.get(name).filter(|value| !value.is_null()) else {
            continue;
        };
        if !field.identifying {
            continue;
        }
        let current = Box::pin(value(guest, name)).await;
        if !current.is_null() && &current != given {
            return true;
        }
    }
    false
}

/// The submission without the identifying values another guest already holds.
pub(crate) async fn unclaimed(
    values: &IndexMap<String, Value>,
    fields: &IndexMap<String, GuestField>,
) -> Result<IndexMap<String, Value>, TicketsError> {
    let mut kept = IndexMap::new();
    for (name, value) in values {
        let free = match fields.get(name) {
            Some(field) if field.identifying && !value.is_null() => {
                Box::pin(owner_of(field, value, false)).await?.is_none()
            }
            _ => true,
        };
        if free {
            kept.insert(name.clone(), value.clone());
        }
    }
    Ok(kept)
}

/// Whether another guest holds this identifying value.
pub(crate) async fn held_by_another(
    field: &GuestField,
    value: &Value,
    guest: &TicketGuest,
) -> Result<bool, TicketsError> {
    Ok(Box::pin(owner_of(field, value, false))
        .await?
        .is_some_and(|owner| owner.id != guest.id))
}

/// Writes values to a guest (nulls skipped).
pub(crate) async fn write(guest: &TicketGuest, values: &IndexMap<String, Value>) -> Result<(), TicketsError> {
    let set: Vec<AttributeData> = values
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| AttributeData::new(name.clone(), AttributeValue::from(value)))
        .collect();
    if !set.is_empty() {
        Box::pin(attributes(guest)).await?.set_many(set).await?;
    }
    Ok(())
}

/// Whether `guest` may hold the ticket's guest links: its guest requester or, while watchers
/// may view, a guest watcher.
pub(crate) async fn is_recipient(ticket: &Ticket, guest_id: crate::keys::TicketId) -> Result<bool, TicketsError> {
    let morph = <TicketGuest as Model>::META.morph;
    let Some(guest_id) = crate::keys::guest_host(&guest_id) else {
        return Ok(false);
    };
    if ticket.requester_type == morph && ticket.requester_id == guest_id {
        return Ok(true);
    }
    if !TicketsConfig::current().watchers_can_view.0 {
        return Ok(false);
    }
    Ok(TicketWatcher::query()
        .filter(TicketWatcher::ticket_id.eq(ticket.id))
        .filter(TicketWatcher::watcher_type.eq(morph.to_owned()))
        .filter(TicketWatcher::watcher_id.eq(guest_id))
        .exists()
        .await?)
}

/// The ticket's guest requester, when its requester is a guest.
pub(crate) async fn requester(ticket: &Ticket) -> Result<Option<TicketGuest>, TicketsError> {
    if ticket.requester_type != <TicketGuest as Model>::META.morph {
        return Ok(None);
    }
    let Some(id) = crate::keys::host_guest(&ticket.requester_id) else {
        return Ok(None);
    };
    Ok(TicketGuest::query().filter(TicketGuest::kept()).find(id).await?)
}

/// Rekeys guest errors from `fields.<name>` to `<prefix>.<name>`.
pub(crate) fn rekey(error: TicketsError, prefix: &str) -> TicketsError {
    match error {
        TicketsError::Validation(errors) => TicketsError::Validation(
            errors
                .into_iter()
                .map(|(key, messages)| match key.strip_prefix("fields.") {
                    Some(name) => (format!("{prefix}.{name}"), messages),
                    None => (key, messages),
                })
                .collect::<indexmap::IndexMap<_, _>>(),
        ),
        other => other,
    }
}
