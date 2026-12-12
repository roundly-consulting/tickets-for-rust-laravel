//! Field definition input checks (the PHP `FieldInput`).

use attributes_for_rust_laravel::Attribute;
use laravel::db::{self, Condition};
use laravel::model::Model;
use laravel::validation::{Rules, ValidationError};
use serde_json::{Map, Value, json};

use crate::config::TicketsConfig;
use crate::data::Text;
use crate::enums::FieldType;
use crate::error::{FieldErrors, TicketsError};
use crate::models::{Ticket, TicketField};

use super::fields::FieldDefinition;

/// The longest regex pattern a field rule may carry.
pub(crate) const MAX_PATTERN_LENGTH: usize = 255;

/// The rules that would query the database: never allowed.
const DATABASE_RULES: [&str; 2] = ["exists", "unique"];

pub(crate) fn invalid(key_message: &'static str, key: &str, rule: &str) -> TicketsError {
    TicketsError::InvalidField {
        key_message,
        key: key.to_owned(),
        rule: rule.to_owned(),
    }
}

/// A key matching `^[a-z][a-z0-9_]{0,63}$`.
pub(crate) fn key(key: &str) -> Result<String, TicketsError> {
    let mut chars = key.chars();
    let valid = chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && key.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if valid {
        Ok(key.to_owned())
    } else {
        Err(invalid("field.invalid_key", key, ""))
    }
}

/// A label with at least one non-blank text.
pub(crate) fn label(key: &str, label: &Text) -> Result<(), TicketsError> {
    if label.is_filled() {
        Ok(())
    } else {
        Err(invalid("field.empty_label", key, ""))
    }
}

/// The stored options of a choice field (`[{value, label: {locale: text}}]`); `None` for the
/// other types.
pub(crate) fn options(key: &str, kind: FieldType, options: &[(String, Text)]) -> Result<Option<Value>, TicketsError> {
    if !kind.has_options() {
        if !options.is_empty() {
            return Err(invalid("field.unexpected_options", key, ""));
        }
        return Ok(None);
    }
    if options.is_empty() {
        return Err(invalid("field.missing_options", key, ""));
    }
    Ok(Some(Value::Array(
        options
            .iter()
            .map(|(value, label)| json!({"value": value, "label": label.to_translations()}))
            .collect(),
    )))
}

/// The allow-listed rules (no database rules; a regex must be a safe, delimited pattern), each
/// one the parser can enforce for a field of `kind`.
pub(crate) fn rules(key: &str, kind: FieldType, rules: &[String]) -> Result<Vec<String>, TicketsError> {
    let allowed = TicketsConfig::current().allowed_rules()?;
    let mut checked = Vec::new();
    for rule in rules {
        let name = super::rules::name_of(rule);
        if !allowed.contains(&name) || DATABASE_RULES.contains(&name.as_str()) {
            return Err(invalid("field.rule_not_allowed", key, rule));
        }
        if name == "regex" {
            let pattern = rule.split_once(':').map_or("", |(_, pattern)| pattern);
            if pattern.is_empty()
                || pattern.chars().count() > MAX_PATTERN_LENGTH
                || super::rules::php_regex(pattern).is_none()
            {
                return Err(invalid("field.rule_not_allowed", key, rule));
            }
        }
        checked.push(rule.clone());
    }
    let mut with_types: Vec<String> = super::fields::type_rule_names(kind)
        .iter()
        .map(|rule| (*rule).to_owned())
        .collect();
    with_types.extend(checked.iter().cloned());
    if let Some(rule) = super::rules::unsupported(&with_types) {
        return Err(invalid("field.rule_not_allowed", key, &rule));
    }
    Ok(checked)
}

/// Refuses a default the field would refuse as a value (errors keyed `default`).
pub(crate) async fn assert_default(
    key: &str,
    kind: FieldType,
    options: Option<&Value>,
    rules: &[String],
    default: Option<&Value>,
) -> Result<(), TicketsError> {
    let Some(default) = default.filter(|value| !value.is_null()) else {
        return Ok(());
    };
    let values: Vec<String> = options.and_then(Value::as_array).map_or_default(|options| {
        options
            .iter()
            .map(|option| match option.get("value") {
                Some(Value::String(text)) => text.clone(),
                Some(other) if !other.is_null() => other.to_string(),
                _ => String::new(),
            })
            .collect()
    });
    let definition = FieldDefinition {
        id: 0,
        key: key.to_owned(),
        kind,
        label: translatable_for_rust_laravel::Translations::default(),
        options: values,
        rules: rules.to_vec(),
        required: false,
        encrypted: false,
        default: None,
        requester_visible: false,
        requester_editable: false,
        category_id: None,
    };
    let label = super::text::attribute("default");
    let checks = definition.checks(Rules::new(), "default", default, false, &label);
    let mut input = Map::new();
    input.insert("default".to_owned(), default.clone());
    match checks.validate(&input).await {
        Ok(()) => Ok(()),
        Err(ValidationError::Invalid(found)) => {
            let mut errors = FieldErrors::new();
            for (name, messages) in found.errors() {
                errors.insert(name.clone(), messages.clone());
            }
            Err(TicketsError::Validation(errors))
        }
        Err(ValidationError::Failed(error)) => Err(TicketsError::lift(error)),
    }
}

/// The fields a key would collide with: a global key collides everywhere, a project key with
/// the global ones and the project's.
fn same_scope(project_type: Option<&str>, project_id: Option<crate::keys::HostKey>) -> Option<Condition> {
    match (project_type, project_id) {
        (Some(kind), Some(id)) => Some(
            TicketField::project_type.is_null()
                | (TicketField::project_type.eq(kind.to_owned()) & TicketField::project_id.eq(id)),
        ),
        _ => None,
    }
}

/// Refuses a key a live field of the scope already has.
pub(crate) async fn assert_key_free(
    key: &str,
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
    except: Option<i64>,
) -> Result<(), TicketsError> {
    let mut taken = TicketField::query()
        .filter(TicketField::key.eq(key.to_owned()))
        .filter(TicketField::kept());
    if let Some(scope) = same_scope(project_type, project_id) {
        taken = taken.filter(scope);
    }
    if let Some(except) = except {
        taken = taken.filter(TicketField::id.ne(except));
    }
    if taken.exists().await? {
        return Err(invalid("field.duplicate_key", key, ""));
    }
    Ok(())
}

/// The tickets (trashed included) of a project scope holding a live value of `key`.
pub(crate) fn tickets_with_value(
    key: &str,
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
    value: Option<&str>,
) -> laravel::db::Builder {
    let mut values = db::table(<Attribute as Model>::META.table)
        .select(["owner_id"])
        .filter(db::col("owner_type").eq(<Ticket as Model>::META.morph))
        .filter(db::col("name").eq(key.to_owned()))
        .filter(db::col("deleted_at").is_null());
    if let Some(value) = value {
        values = values.filter(db::col("value").eq(value.to_owned()));
    }
    let mut tickets = db::table(<Ticket as Model>::META.table).filter(db::col("id").is_in(values));
    if let (Some(kind), Some(id)) = (project_type, project_id) {
        tickets = tickets
            .filter(db::col("project_type").eq(kind.to_owned()))
            .filter(db::col("project_id").eq(id));
    }
    tickets
}

/// Refuses a new field whose key a trashed field of the scope still keeps values under.
pub(crate) async fn assert_no_kept_values(
    key: &str,
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
) -> Result<(), TicketsError> {
    let mut trashed = TicketField::query()
        .filter(TicketField::key.eq(key.to_owned()))
        .filter(TicketField::only_trashed());
    if let Some(scope) = same_scope(project_type, project_id) {
        trashed = trashed.filter(scope);
    }
    if !trashed.exists().await? {
        return Ok(());
    }
    if tickets_with_value(key, project_type, project_id, None).exists().await? {
        return Err(invalid("field.kept_values", key, ""));
    }
    Ok(())
}
