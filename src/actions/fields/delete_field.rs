//! Deletes a custom field.

use laravel::model::update;

use crate::error::TicketsError;
use crate::models::TicketField;
use crate::support::locks;

/// Trashes a field definition (the PHP `DeleteFieldAction`); its values stay until pruned.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteField;

impl DeleteField {
    /// Deletes the field.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, field: TicketField) -> Result<TicketField, TicketsError> {
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::FIELDS)).await?;
            let mut field = field.clone();
            update!(field {
                deleted_at: Some(crate::support::dates::now())
            })
            .await?;
            Ok(field)
        })
        .await
    }
}
