//! Restores a trashed custom field.

use laravel::model::update;

use crate::error::TicketsError;
use crate::models::TicketField;
use crate::support::{field_input, locks};

/// Restores a trashed field definition (the PHP `RestoreFieldAction`), unless a live field of
/// the scope took its key meanwhile.
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreField;

impl RestoreField {
    /// Restores the field.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidField`] (`field.duplicate_key`).
    pub async fn execute(&self, field: TicketField) -> Result<TicketField, TicketsError> {
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::FIELDS)).await?;
            let mut field = field.clone();
            if field.deleted_at.is_some() {
                field_input::assert_key_free(
                    &field.key,
                    field.project_type.as_deref(),
                    field.project_id,
                    Some(field.id),
                )
                .await?;
                update!(field { deleted_at: None }).await?;
            }
            Ok(field)
        })
        .await
    }
}
