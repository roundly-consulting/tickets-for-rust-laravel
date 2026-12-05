//! Changes a custom field definition.

use laravel::model::update;
use serde_json::Value;

use crate::data::{Text, UpdateField as UpdateFieldData};
use crate::enums::FieldType;
use crate::error::TicketsError;
use crate::models::TicketField;
use crate::support::{field_input, locks};

/// Changes a field definition (the PHP `UpdateFieldAction`): its type and encryption lock once
/// values exist, and an option still in use cannot go.
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateField;

impl UpdateField {
    /// Applies the changes.
    ///
    /// # Errors
    ///
    /// [`TicketsError::FieldLocked`], [`TicketsError::InvalidField`] or
    /// [`TicketsError::Validation`] (the default).
    // The PHP action's steps, in order, in one transaction.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(&self, field: TicketField, data: UpdateFieldData) -> Result<TicketField, TicketsError> {
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::FIELDS)).await?;
            let mut field = TicketField::query()
                .find(field.id)
                .await?
                .unwrap_or_else(|| field.clone());
            let key = field.key.clone();
            let kind = data.kind.unwrap_or(field.kind);
            let used = Box::pin(has_values(&field)).await?;
            if kind != field.kind && used {
                return Err(locked("type", &key, Vec::new()));
            }
            if data.encrypted.is_some_and(|encrypted| encrypted != field.encrypted) && used {
                return Err(locked("encryption", &key, Vec::new()));
            }
            let options = if data.options.is_some() || kind != field.kind {
                let input = data.options.clone().unwrap_or_else(|| option_input(&field, kind));
                let options = field_input::options(&key, kind, &input)?;
                if used {
                    Box::pin(assert_options_kept(&field, options.as_ref())).await?;
                }
                Some(options)
            } else {
                None
            };
            let rules = data
                .rules
                .as_ref()
                .map(|rules| field_input::rules(&key, kind, rules))
                .transpose()?;
            if rules.is_none() && kind != field.kind {
                field_input::rules(&key, kind, &field.rule_list())?;
            }
            if let Some(label) = &data.label {
                field_input::label(&key, label)?;
            }
            // The default as the changed field would take it as a value.
            let effective_options = options.clone().unwrap_or_else(|| field.options.clone());
            let effective_rules = rules.clone().unwrap_or_else(|| field.rule_list());
            let effective_default = data.default.clone().unwrap_or_else(|| field.default.clone());
            Box::pin(field_input::assert_default(
                &key,
                kind,
                effective_options.as_ref(),
                &effective_rules,
                effective_default.as_ref(),
            ))
            .await?;
            if let Some(options) = options {
                update!(field { options: options }).await?;
            }
            if let Some(label) = &data.label {
                let merged = label.merged_into(&field.label);
                update!(field { label: merged }).await?;
            }
            if let Some(help) = &data.help {
                let merged = help
                    .as_ref()
                    .map(|text: &Text| text.merged_into(&field.help.clone().unwrap_or_default()));
                update!(field { help: merged }).await?;
            }
            if let Some(rules) = rules {
                let stored = if rules.is_empty() {
                    None
                } else {
                    Some(Value::from(rules))
                };
                update!(field { rules: stored }).await?;
            }
            if let Some(required) = data.required {
                update!(field { required: required }).await?;
            }
            if let Some(encrypted) = data.encrypted {
                update!(field { encrypted: encrypted }).await?;
            }
            if let Some(default) = data.default.clone() {
                update!(field {
                    default: default.filter(|value| !value.is_null())
                })
                .await?;
            }
            if let Some(visible) = data.requester_visible {
                update!(field {
                    requester_visible: visible
                })
                .await?;
            }
            if let Some(editable) = data.requester_editable {
                update!(field {
                    requester_editable: editable
                })
                .await?;
            }
            if let Some(position) = data.position {
                update!(field { position: position }).await?;
            }
            if let Some(active) = data.active {
                update!(field { is_active: active }).await?;
            }
            if kind != field.kind {
                update!(field { kind: kind }).await?;
            }
            Ok(field)
        })
        .await
    }
}

fn locked(kind: &'static str, key: &str, options: Vec<String>) -> TicketsError {
    TicketsError::FieldLocked {
        kind,
        key: key.to_owned(),
        options,
    }
}

async fn has_values(field: &TicketField) -> Result<bool, TicketsError> {
    Ok(
        field_input::tickets_with_value(&field.key, field.project_type.as_deref(), field.project_id, None)
            .exists()
            .await?,
    )
}

/// The current options as input, for a type change between choice types.
fn option_input(field: &TicketField, kind: FieldType) -> Vec<(String, Text)> {
    if !kind.has_options() {
        return Vec::new();
    }
    field
        .option_list()
        .into_iter()
        .map(|option| {
            let pairs = option
                .label
                .iter()
                .map(|(locale, text)| (locale.to_owned(), text.to_owned()))
                .collect();
            (option.value, Text::Locales(pairs))
        })
        .collect()
}

async fn assert_options_kept(field: &TicketField, options: Option<&Value>) -> Result<(), TicketsError> {
    let kept: Vec<String> = options.and_then(Value::as_array).map_or_default(|options| {
        options
            .iter()
            .filter_map(|option| option.get("value").and_then(Value::as_str).map(str::to_owned))
            .collect()
    });
    let dropped: Vec<String> = field
        .option_list()
        .into_iter()
        .map(|option| option.value)
        .filter(|value| !kept.contains(value))
        .collect();
    if dropped.is_empty() {
        return Ok(());
    }
    if field.kind == FieldType::Multiselect {
        return Err(locked("options", &field.key, dropped));
    }
    let mut in_use = Vec::new();
    for value in dropped {
        let used = field_input::tickets_with_value(&field.key, None, None, Some(&value))
            .exists()
            .await?;
        if used {
            in_use.push(value);
        }
    }
    if in_use.is_empty() {
        Ok(())
    } else {
        Err(locked("options", &field.key, in_use))
    }
}
