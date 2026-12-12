use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use translatable_for_rust_laravel::{HasTranslations, TranslatableColumn, Translations};

use crate::enums::FieldType;

/// A choice of a select or multiselect field, as the PHP twin stores it:
/// `{value, label: {locale: text}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldOption {
    /// The stored value.
    pub value: String,
    /// The label per locale.
    pub label: Translations,
}

/// A custom field definition: global, per project and/or per category (and its descendants).
// One switch per PHP column.
#[allow(clippy::struct_excessive_bools)]
#[model]
pub struct TicketField {
    /// The key.
    pub id: i64,
    /// The project's morph name.
    pub project_type: Option<String>,
    /// The project's key.
    pub project_id: Option<crate::keys::HostKey>,
    /// The category it applies under.
    pub category_id: Option<i64>,
    /// The field key (`serial`).
    pub key: String,
    /// The label, per locale.
    pub label: Translations,
    /// The help text, per locale.
    pub help: Option<Translations>,
    /// The type.
    #[column("type")]
    pub kind: FieldType,
    /// The choices of a select field (`[{value, label}]`).
    pub options: Option<Value>,
    /// Extra validation rules (`["min:3"]`).
    pub rules: Option<Value>,
    /// Whether a value is required.
    #[default]
    pub required: bool,
    /// Whether values are stored encrypted.
    #[default]
    pub encrypted: bool,
    /// The default value (JSON).
    pub default: Option<Value>,
    /// Whether the requester sees the value.
    #[default]
    pub requester_visible: bool,
    /// Whether the requester may set the value.
    #[default]
    pub requester_editable: bool,
    /// The position.
    #[default]
    pub position: i64,
    /// Whether it is in use.
    #[default]
    pub is_active: bool,
    /// When created.
    pub created_at: Option<Timestamp>,
    /// When last changed.
    pub updated_at: Option<Timestamp>,
    /// When trashed.
    pub deleted_at: Option<Timestamp>,
}

impl TicketField {
    /// Rows not trashed.
    #[must_use]
    pub fn kept() -> laravel::db::Condition {
        Self::deleted_at.is_null()
    }

    /// Trashed rows only.
    #[must_use]
    pub fn only_trashed() -> laravel::db::Condition {
        Self::deleted_at.is_not_null()
    }

    /// The project, if any.
    #[must_use]
    pub fn project(&self) -> Option<ModelRef> {
        match (&self.project_type, self.project_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::host_ref(&id))),
            _ => None,
        }
    }

    /// The choices.
    #[must_use]
    pub fn option_list(&self) -> Vec<FieldOption> {
        self.options
            .clone()
            .and_then(|options| serde_json::from_value(options).ok())
            .unwrap_or_default()
    }

    /// The extra rules.
    #[must_use]
    pub fn rule_list(&self) -> Vec<String> {
        self.rules
            .clone()
            .and_then(|rules| serde_json::from_value(rules).ok())
            .unwrap_or_default()
    }
}

impl HasTranslations for TicketField {
    fn translatable() -> Vec<TranslatableColumn<Self>> {
        vec![Self::label.into(), Self::help.into()]
    }
}

/// Builds [`TicketField`] rows.
#[factory(TicketField)]
pub struct TicketFieldFactory;

impl TicketFieldFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TicketField> {
        let key = format!("field_{}", fake.unique().number(1..=1_000_000_i64));
        create!(TicketField {
            label: Translations::from_pairs([("en", key.clone())]).unwrap_or_default(),
            key,
            kind: FieldType::Text,
            requester_visible: true,
            is_active: true,
        })
    }
}
