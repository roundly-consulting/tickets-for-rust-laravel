//! Creates a tag.

use laravel::model::{create, update};

use crate::data::TagData;
use crate::error::TicketsError;
use crate::models::TicketTag;
use crate::support::{locks, tags};

/// Creates a tag (the PHP `CreateTagAction`): a trashed tag of the same slug comes back.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateTag;

impl CreateTag {
    /// Creates the tag.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidTag`] for a bad name or colour, or a live duplicate.
    pub async fn execute(&self, data: TagData) -> Result<TicketTag, TicketsError> {
        Box::pin(store(data, false)).await
    }
}

/// Creates the tag; with `or_existing` a live tag of the same slug is returned instead of
/// refused.
pub(crate) async fn store(data: TagData, or_existing: bool) -> Result<TicketTag, TicketsError> {
    let name = tags::name(&data.name)?;
    let color = tags::color(data.color.as_deref())?;
    locks::transaction(async move || {
        Box::pin(locks::advisory(locks::TAGS)).await?;
        let (project_type, project_id) = crate::support::references::morph(data.project.as_ref())?;
        let existing = Box::pin(tags::find(&name, project_type.as_deref(), project_id)).await?;
        if let Some(mut existing) = existing {
            if existing.trashed() {
                update!(existing { deleted_at: None }).await?;
                if let Some(color) = color.clone() {
                    update!(existing { color: Some(color) }).await?;
                }
                return Ok(existing);
            }
            if or_existing {
                return Ok(existing);
            }
            return Err(TicketsError::InvalidTag {
                key_message: "tag.duplicate",
                value: name.clone(),
            });
        }
        Ok(create!(TicketTag {
            project_type: project_type,
            project_id: project_id,
            name: name.clone(),
            color: color.clone(),
        })
        .await?)
    })
    .await
}
