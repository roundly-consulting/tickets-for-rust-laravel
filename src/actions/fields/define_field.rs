//! Defines a custom field.

use laravel::model::create;
use serde_json::Value;

use crate::data::{FieldData, Text};
use crate::error::TicketsError;
use crate::models::TicketField;
use crate::support::{field_input, locks, references, tree};

/// Defines a custom field (the PHP `DefineFieldAction`): global, per project or per category.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefineField;

impl DefineField {
    /// Defines the field.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidField`]: a bad key, label, option or rule, a key taken in the
    /// scope, or values a trashed field still keeps; [`TicketsError::Validation`] for a default
    /// the field would refuse.
    pub async fn execute(&self, data: FieldData) -> Result<TicketField, TicketsError> {
        let key = field_input::key(&data.key)?;
        field_input::label(&key, &data.label)?;
        let options = field_input::options(&key, data.kind, &data.options)?;
        let rules = field_input::rules(&key, data.kind, &data.rules)?;
        Box::pin(field_input::assert_default(
            &key,
            data.kind,
            options.as_ref(),
            &rules,
            data.default.as_ref(),
        ))
        .await?;
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::FIELDS)).await?;
            let (mut project_type, mut project_id) = references::morph(data.project.as_ref())?;
            let category = match data.category {
                Some(id) => Some(Box::pin(tree::resolve(id)).await?),
                None => None,
            };
            if let Some(category) = &category
                && category.project_type.is_some()
            {
                if data.project.is_some()
                    && (category.project_type != project_type || category.project_id != project_id)
                {
                    return Err(crate::support::category_input::error("category.project_mismatch"));
                }
                (project_type, project_id) = (category.project_type.clone(), category.project_id);
            }
            Box::pin(field_input::assert_key_free(
                &key,
                project_type.as_deref(),
                project_id,
                None,
            ))
            .await?;
            Box::pin(field_input::assert_no_kept_values(
                &key,
                project_type.as_deref(),
                project_id,
            ))
            .await?;
            Ok(create!(TicketField {
                project_type: project_type,
                project_id: project_id,
                category_id: category.as_ref().map(|category| category.id),
                key: key.clone(),
                label: data.label.to_translations(),
                help: data.help.as_ref().map(Text::to_translations),
                kind: data.kind,
                options: options.clone(),
                rules: if rules.is_empty() {
                    None
                } else {
                    Some(Value::from(rules.clone()))
                },
                required: data.required,
                encrypted: data.encrypted,
                default: data.default.clone().filter(|value| !value.is_null()),
                requester_visible: data.requester_visible,
                requester_editable: data.requester_editable,
                position: data.position,
                is_active: data.active,
            })
            .await?)
        })
        .await
    }
}
