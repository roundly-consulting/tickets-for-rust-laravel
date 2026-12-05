//! Changes a category.

use laravel::model::update;

use crate::data::UpdateCategory as UpdateCategoryData;
use crate::error::TicketsError;
use crate::models::TicketCategory;
use crate::support::{category_input, locks};

/// Changes a category's name, description, position, state and defaults (the PHP
/// `UpdateCategoryAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateCategory;

impl UpdateCategory {
    /// Applies the changes.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidCategory`] for an empty name or a bad default.
    pub async fn execute(
        &self,
        category: TicketCategory,
        data: UpdateCategoryData,
    ) -> Result<TicketCategory, TicketsError> {
        if let Some(name) = &data.name {
            category_input::name(name)?;
        }
        let priority = match &data.default_priority {
            Some(value) => Some(Box::pin(category_input::priority(value.as_deref())).await?),
            None => None,
        };
        let due_in = match &data.default_due_in {
            Some(value) => Some(category_input::due_in(value.as_deref())?),
            None => None,
        };
        let assignee = data
            .default_assignee
            .as_ref()
            .map(|assignee| category_input::assignee(assignee.as_ref()))
            .transpose()?;
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::CATEGORIES)).await?;
            let mut category = TicketCategory::query()
                .find(category.id)
                .await?
                .unwrap_or_else(|| category.clone());
            if let Some(name) = &data.name {
                let merged = name.merged_into(&category.name);
                update!(category { name: merged }).await?;
            }
            if let Some(description) = &data.description {
                let merged = description
                    .as_ref()
                    .map(|text| text.merged_into(&category.description.clone().unwrap_or_default()));
                update!(category { description: merged }).await?;
            }
            if let Some(position) = data.position {
                update!(category { position: position }).await?;
            }
            if let Some(active) = data.active {
                update!(category { is_active: active }).await?;
            }
            if let Some(priority) = priority.clone() {
                update!(category {
                    default_priority: priority
                })
                .await?;
            }
            if let Some(due_in) = due_in.clone() {
                update!(category { default_due_in: due_in }).await?;
            }
            if let Some((kind, id)) = assignee.clone() {
                update!(category {
                    default_assignee_type: kind,
                    default_assignee_id: id,
                })
                .await?;
            }
            Ok(category)
        })
        .await
    }
}
