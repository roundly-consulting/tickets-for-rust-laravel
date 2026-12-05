//! Finds or creates the guest a submission identifies.

use attributes_for_rust_laravel::{AttributeData, AttributeValue, AttributesError};
use indexmap::IndexMap;
use laravel::model::{create, update};
use serde_json::Value;

use crate::config::{GuestField, TicketsConfig};
use crate::data::GuestData;
use crate::error::TicketsError;
use crate::models::TicketGuest;
use crate::support::{guests, locks};

/// Resolves a guest by its identifying fields (the PHP `ResolveGuestAction`): the guest whose
/// identifying value matches (filled with what it lacks), else a new guest. Errors are keyed
/// `fields.<name>`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveGuest;

impl ResolveGuest {
    /// Resolves the guest.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] for invalid fields.
    pub async fn execute(&self, data: GuestData) -> Result<TicketGuest, TicketsError> {
        let fields = guests::fields()?;
        let values = Box::pin(guests::validated(&data.fields, &fields, false, "fields")).await?;
        locks::transaction(async move || {
            let found = Box::pin(guests::matching(&values, &fields, false)).await?;
            if let Some(found) = &found
                && !guests::conflicts(found, &values, &fields).await
            {
                return Box::pin(fill(found.clone(), &values, &fields)).await;
            }
            let create_values = match found {
                None => values.clone(),
                Some(_) => Box::pin(guests::unclaimed(&values, &fields)).await?,
            };
            match Box::pin(store(&create_values)).await {
                Ok(guest) => Ok(guest),
                Err(error) if is_duplicate(&error) => {
                    Box::pin(guests::matching(&values, &fields, true)).await?.ok_or(error)
                }
                Err(error) => Err(error),
            }
        })
        .await
    }
}

fn is_duplicate(error: &TicketsError) -> bool {
    match error {
        TicketsError::Framework(error) => {
            matches!(
                error.downcast_ref::<AttributesError>(),
                Some(AttributesError::Duplicate { .. })
            ) || laravel::db::is_unique_violation(error)
        }
        _ => false,
    }
}

async fn store(values: &IndexMap<String, Value>) -> Result<TicketGuest, TicketsError> {
    let values = values.clone();
    locks::transaction(async move || {
        let guest = create!(TicketGuest {}).await?;
        Box::pin(guests::write(&guest, &values)).await?;
        Ok(guest)
    })
    .await
}

async fn fill(
    mut guest: TicketGuest,
    values: &IndexMap<String, Value>,
    fields: &IndexMap<String, GuestField>,
) -> Result<TicketGuest, TicketsError> {
    if guest.deleted_at.is_some() {
        update!(guest { deleted_at: None }).await?;
    }
    let update_on_resolve = TicketsConfig::current().guests_update_on_resolve.0;
    let mut changes = Vec::new();
    for (name, value) in values {
        if value.is_null() {
            continue;
        }
        let Some(field) = fields.get(name) else {
            continue;
        };
        let current = Box::pin(guests::value(&guest, name)).await;
        if current.is_null() {
            if !field.identifying || !guests::held_by_another(field, value, &guest).await? {
                changes.push(AttributeData::new(name.clone(), AttributeValue::from(value)));
            }
            continue;
        }
        if !field.identifying && &current != value && update_on_resolve {
            changes.push(AttributeData::new(name.clone(), AttributeValue::from(value)));
        }
    }
    if !changes.is_empty() {
        Box::pin(guests::attributes(&guest)).await?.set_many(changes).await?;
    }
    Ok(guest)
}
