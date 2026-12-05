//! Moves a category in the tree.

use laravel::model::update;

use crate::error::TicketsError;
use crate::models::TicketCategory;
use crate::support::{category_input, locks, tree};

/// Moves a category under another parent (or to the top) and/or to a position (the PHP
/// `MoveCategoryAction`), refusing a cycle, a foreign parent and a tree too deep.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveCategory;

impl MoveCategory {
    /// Moves the category.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidCategory`]: a cycle, another project, too deep.
    pub async fn execute(
        &self,
        category: TicketCategory,
        parent: Option<i64>,
        position: Option<i64>,
    ) -> Result<TicketCategory, TicketsError> {
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::CATEGORIES)).await?;
            let mut category = TicketCategory::query()
                .find(category.id)
                .await?
                .unwrap_or_else(|| category.clone());
            let parent = match parent {
                Some(id) => Some(Box::pin(tree::resolve(id)).await?),
                None => None,
            };
            if let Some(parent) = &parent {
                let chain = Box::pin(tree::chain(parent)).await?;
                if chain.iter().any(|ancestor| ancestor.id == category.id) {
                    return Err(category_input::error("category.cycle"));
                }
                if parent.project_type.is_some()
                    && (parent.project_type != category.project_type || parent.project_id != category.project_id)
                {
                    return Err(category_input::error("category.project_mismatch"));
                }
                let max = tree::max_depth();
                if chain.len() + 1 + Box::pin(tree::height(&category)).await? > max {
                    return Err(category_input::too_deep(max));
                }
            }
            let position = position.unwrap_or(category.position);
            update!(category {
                parent_id: parent.as_ref().map(|parent| parent.id),
                position: position,
            })
            .await?;
            Ok(category)
        })
        .await
    }
}
