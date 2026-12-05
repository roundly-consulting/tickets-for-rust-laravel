//! Changes a guest's fields.

use attributes_for_rust_laravel::{AttributeData, AttributeValue};

use crate::data::GuestData;
use crate::error::{TicketsError, message};
use crate::models::TicketGuest;
use crate::support::{guests, locks};

/// Changes a guest's fields (the PHP `UpdateGuestAction`): only the given ones; a null clears.
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateGuest;

impl UpdateGuest {
    /// Updates the guest.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] for invalid fields, or an identifying value another guest holds.
    pub async fn execute(&self, guest: TicketGuest, data: GuestData) -> Result<TicketGuest, TicketsError> {
        let fields = guests::fields()?;
        let values = Box::pin(guests::validated(&data.fields, &fields, true, "fields")).await?;
        for (name, value) in &values {
            if let Some(field) = fields.get(name)
                && !value.is_null()
                && field.identifying
                && Box::pin(guests::held_by_another(field, value, &guest)).await?
            {
                return Err(TicketsError::invalid(
                    format!("fields.{name}"),
                    message("guest.taken", &[("field", name)]),
                ));
            }
        }
        locks::transaction(async move || {
            let handle = Box::pin(guests::attributes(&guest)).await?;
            let set: Vec<AttributeData> = values
                .iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(name, value)| AttributeData::new(name.clone(), AttributeValue::from(value)))
                .collect();
            let clear: Vec<String> = values
                .iter()
                .filter(|(_, value)| value.is_null())
                .map(|(name, _)| name.clone())
                .collect();
            if !set.is_empty() {
                handle.set_many(set).await?;
            }
            if !clear.is_empty() {
                handle.forget_with(clear, true).await?;
            }
            Ok(guest.clone())
        })
        .await
    }
}
