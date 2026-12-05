//! Renames or recolours a tag.

use laravel::model::update;

use crate::data::UpdateTag as UpdateTagData;
use crate::error::TicketsError;
use crate::models::TicketTag;
use crate::support::{locks, tags};

/// Renames or recolours a tag (the PHP `UpdateTagAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateTag;

impl UpdateTag {
    /// Applies the changes.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidTag`] for a bad name or colour, or a name another tag of the scope
    /// holds.
    pub async fn execute(&self, tag: TicketTag, data: UpdateTagData) -> Result<TicketTag, TicketsError> {
        let name = data.name.as_deref().map(tags::name).transpose()?;
        let color = data.color.map(|color| tags::color(color.as_deref())).transpose()?;
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::TAGS)).await?;
            let mut tag = tag.clone();
            if let Some(name) = &name {
                let taken = Box::pin(tags::find(name, tag.project_type.as_deref(), tag.project_id)).await?;
                if taken.is_some_and(|taken| taken.id != tag.id) {
                    return Err(TicketsError::InvalidTag {
                        key_message: "tag.duplicate",
                        value: name.clone(),
                    });
                }
                update!(tag { name: name.clone() }).await?;
            }
            if let Some(color) = color.clone() {
                update!(tag { color: color }).await?;
            }
            Ok(tag)
        })
        .await
    }
}
