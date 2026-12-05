//! Deletes a category.

use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketCategory};
use crate::support::{actor, category_input, locks, tree};

use super::super::tickets::ChangeCategory;

/// Trashes a category without subcategories (the PHP `DeleteCategoryAction`); its live
/// tickets move to `reassign_to` first.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteCategory;

impl DeleteCategory {
    /// Deletes the category.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidCategory`]: subcategories, tickets with nowhere to go, a bad target.
    pub async fn execute(
        &self,
        category: TicketCategory,
        reassign_to: Option<i64>,
        by: Option<ModelRef>,
    ) -> Result<TicketCategory, TicketsError> {
        let by = actor::resolve(by, false);
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::CATEGORIES)).await?;
            let children = TicketCategory::query()
                .filter(TicketCategory::parent_id.eq(category.id))
                .filter(TicketCategory::kept())
                .exists()
                .await?;
            if children {
                return Err(category_input::error("category.has_children"));
            }
            let tickets = Ticket::query()
                .filter(Ticket::category_id.eq(category.id))
                .filter(Ticket::kept())
                .order_by(Ticket::id.asc())
                .get()
                .await?;
            if !tickets.is_empty() {
                let Some(reassign_to) = reassign_to else {
                    return Err(category_input::error("category.in_use"));
                };
                let target = Box::pin(tree::resolve(reassign_to)).await?;
                if target.id == category.id {
                    return Err(category_input::error("category.same_target"));
                }
                if !target.is_active {
                    return Err(category_input::error("category.inactive"));
                }
                if target.project_type.is_some()
                    && (target.project_type != category.project_type || target.project_id != category.project_id)
                {
                    return Err(category_input::error("category.project_mismatch"));
                }
                for ticket in tickets {
                    Box::pin(ChangeCategory.execute(ticket, Some(target.id), by.clone(), by.is_none())).await?;
                }
            }
            let mut category = category.clone();
            update!(category {
                deleted_at: Some(crate::support::dates::now())
            })
            .await?;
            Ok(category)
        })
        .await
    }
}
