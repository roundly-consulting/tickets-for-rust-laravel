//! Creates a category.

use laravel::model::create;

use crate::data::CategoryData;
use crate::error::TicketsError;
use crate::models::TicketCategory;
use crate::support::{category_input, locks, references, tree};

/// Creates a category (the PHP `CreateCategoryAction`): under a parent of the same project,
/// within the depth cap.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateCategory;

impl CreateCategory {
    /// Creates the category.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidCategory`] for an empty name, a bad default, a foreign parent or
    /// a tree too deep; [`TicketsError::InvalidAssignee`] for a default assignee that cannot
    /// take tickets.
    pub async fn execute(&self, data: CategoryData) -> Result<TicketCategory, TicketsError> {
        category_input::name(&data.name)?;
        let priority = Box::pin(category_input::priority(data.default_priority.as_deref())).await?;
        let due_in = category_input::due_in(data.default_due_in.as_deref())?;
        let (assignee_type, assignee_id) = category_input::assignee(data.default_assignee.as_ref())?;
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::CATEGORIES)).await?;
            let (mut project_type, mut project_id) = references::morph(data.project.as_ref())?;
            let parent = match data.parent {
                Some(id) => Some(Box::pin(tree::resolve(id)).await?),
                None => None,
            };
            if let Some(parent) = &parent {
                if parent.project_type.is_some() && data.project.is_none() {
                    (project_type, project_id) = (parent.project_type.clone(), parent.project_id);
                }
                if parent.project_type.is_some()
                    && (parent.project_type != project_type || parent.project_id != project_id)
                {
                    return Err(category_input::error("category.project_mismatch"));
                }
                let max = tree::max_depth();
                if Box::pin(tree::chain(parent)).await?.len() + 1 > max {
                    return Err(category_input::too_deep(max));
                }
            }
            Ok(create!(TicketCategory {
                parent_id: parent.as_ref().map(|parent| parent.id),
                project_type: project_type,
                project_id: project_id,
                name: data.name.to_translations(),
                description: data.description.as_ref().map(crate::data::Text::to_translations),
                position: data.position,
                is_active: data.active,
                default_priority: priority.clone(),
                default_due_in: due_in.clone(),
                default_assignee_type: assignee_type.clone(),
                default_assignee_id: assignee_id,
            })
            .await?)
        })
        .await
    }
}
