//! Restores a trashed category.

use laravel::model::update;

use crate::error::TicketsError;
use crate::models::TicketCategory;
use crate::support::locks;

/// Restores a trashed category (the PHP `RestoreCategoryAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreCategory;

impl RestoreCategory {
    /// Restores the category (a live one is returned as it is).
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, category: TicketCategory) -> Result<TicketCategory, TicketsError> {
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::CATEGORIES)).await?;
            let mut category = category.clone();
            if category.deleted_at.is_some() {
                update!(category { deleted_at: None }).await?;
            }
            Ok(category)
        })
        .await
    }
}
