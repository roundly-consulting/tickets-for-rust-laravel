//! Custom fields (the PHP `FieldSetResolver`, `FieldDefinition` and `WriteFieldValuesAction`
//! reads): the field set of a ticket, validation of values with the PHP messages, and the
//! attributes owner the values are stored under.

use attributes_for_rust_laravel::{AttributeDefinition, AttributeValue, Owner, OwnerAttributes};
use indexmap::IndexMap;
use laravel::db::Condition;
use laravel::validation::{Rule, Rules, ValidationError};
use package_toolkit_for_rust_laravel::locale;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};
use translatable_for_rust_laravel::Translations;

use crate::config::TicketsConfig;
use crate::enums::FieldType;
use crate::error::{FieldErrors, TicketsError};
use crate::models::{Ticket, TicketField};
use crate::support::rules;
use crate::support::{tree, visibility};

/// A custom field as it applies to a ticket: the definition row, resolved.
// One switch per PHP column.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDefinition {
    /// The row key.
    pub id: i64,
    /// The key.
    pub key: String,
    /// The type.
    pub kind: FieldType,
    /// The label per locale.
    pub label: Translations,
    /// The allowed values of a select field.
    pub options: Vec<String>,
    /// The definition's own rules.
    pub rules: Vec<String>,
    /// Whether a value is required.
    pub required: bool,
    /// Whether values are stored encrypted.
    pub encrypted: bool,
    /// The default value.
    pub default: Option<Value>,
    /// Whether the requester sees it.
    pub requester_visible: bool,
    /// Whether the requester may set it.
    pub requester_editable: bool,
    /// The category it applies under.
    pub category_id: Option<i64>,
}

impl FieldDefinition {
    /// From a definition row.
    #[must_use]
    pub fn from_row(field: &TicketField) -> Self {
        Self {
            id: field.id,
            key: field.key.clone(),
            kind: field.kind,
            label: field.label.clone(),
            options: field.option_list().into_iter().map(|option| option.value).collect(),
            rules: field.rule_list(),
            required: field.required,
            encrypted: field.encrypted,
            default: field.default.clone().filter(|value| !value.is_null()),
            requester_visible: field.requester_visible,
            requester_editable: field.requester_editable,
            category_id: field.category_id,
        }
    }

    /// The label in the current locale, else the fallback, else the first, else the key.
    #[must_use]
    pub fn label_text(&self) -> String {
        let text = self
            .label
            .get(&locale::current())
            .or_else(|| self.label.get(&locale::fallback()))
            .or_else(|| self.label.iter().next().map(|(_, text)| text))
            .unwrap_or_default();
        if text.is_empty() {
            self.key.clone()
        } else {
            text.to_owned()
        }
    }

    /// The attribute definition the value is stored under.
    #[must_use]
    pub fn attribute_definition(&self) -> AttributeDefinition {
        let mut definition = AttributeDefinition::new(self.key.clone(), self.kind.attribute_type());
        if self.encrypted {
            definition = definition.encrypted();
        }
        if let Some(default) = &self.default {
            definition = definition.default_value(AttributeValue::from(default));
        }
        definition
    }

    /// The type's rules for `value` (Laravel's `string|max:255`, `integer`, …).
    fn type_rules(&self, value: &Value) -> Vec<String> {
        let _ = value;
        type_rule_names(self.kind)
            .iter()
            .map(|rule| (*rule).to_owned())
            .collect()
    }

    /// Adds this field's checks for `value` to `checks` under the flat input `name`.
    fn add_rules(&self, checks: Rules, name: &str, value: &Value, defer_required: bool) -> Rules {
        let label = self.label_text();
        self.checks(checks, name, value, defer_required, &label)
    }

    /// Adds this field's checks for `value` under `name`, labelled `label`.
    pub(crate) fn checks(&self, checks: Rules, name: &str, value: &Value, defer_required: bool, label: &str) -> Rules {
        let mut strings = self.type_rules(value);
        strings.extend(self.rules.iter().cloned());
        let parsed = rules::parse(&strings, value);
        let mut list: Vec<Rule> = Vec::new();
        if self.required && !defer_required {
            list.push(Rule::required());
        }
        list.extend(parsed.rules);
        if self.kind == FieldType::Select {
            list.push(Rule::one_of(self.options.clone()));
        }
        let label = label.to_owned();
        let mut checks = checks
            .field(name.to_owned(), list)
            .label(name.to_owned(), label.clone());
        if !self.required || defer_required {
            checks = checks.nullable(name.to_owned());
        }
        if self.kind == FieldType::Multiselect {
            checks = checks
                .each_value(name.to_owned(), [Rule::string(), Rule::one_of(self.options.clone())])
                .item_label(name.to_owned(), label);
        }
        checks
    }
}

/// The condition keeping fields of a project scope: global ones and the project's.
fn scope_condition(project_type: Option<&str>, project_id: Option<crate::keys::HostKey>) -> Condition {
    match (project_type, project_id) {
        (Some(kind), Some(id)) => {
            TicketField::project_type.is_null()
                | (TicketField::project_type.eq(kind.to_owned()) & TicketField::project_id.eq(id))
        }
        _ => TicketField::project_type.is_null(),
    }
}

/// The fields that apply to a scope: active (unless `active_only` is off), global or of the
/// project, for every category or one of the category's chain, by position.
pub(crate) async fn for_scope(
    project_type: Option<&str>,
    project_id: Option<crate::keys::HostKey>,
    category_id: Option<i64>,
    active_only: bool,
) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
    let chain = Box::pin(tree::chain_ids(category_id)).await?;
    let mut query = TicketField::query()
        .filter(TicketField::kept())
        .filter(scope_condition(project_type, project_id))
        .filter(TicketField::category_id.is_null() | TicketField::category_id.is_in(chain));
    if active_only {
        query = query.filter(TicketField::is_active.eq(true));
    }
    let rows = query
        .order_by(TicketField::position.asc())
        .order_by(TicketField::id.asc())
        .get()
        .await?;
    let mut definitions = IndexMap::new();
    for row in &rows {
        definitions.insert(row.key.clone(), FieldDefinition::from_row(row));
    }
    Ok(definitions)
}

/// The active fields of a ticket.
pub(crate) async fn for_ticket(ticket: &Ticket) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
    Box::pin(for_scope(
        ticket.project_type.as_deref(),
        ticket.project_id,
        ticket.category_id,
        true,
    ))
    .await
}

/// Every live field key a ticket's scope covers (inactive ones included).
pub(crate) async fn known_keys(ticket: &Ticket) -> Result<Vec<String>, TicketsError> {
    Ok(for_scope(
        ticket.project_type.as_deref(),
        ticket.project_id,
        ticket.category_id,
        false,
    )
    .await?
    .into_keys()
    .collect())
}

/// The attributes handle of a ticket, under its field set's definitions.
pub(crate) async fn owner(ticket: &Ticket) -> Result<OwnerAttributes, TicketsError> {
    let definitions = for_ticket(ticket)
        .await?
        .values()
        .map(FieldDefinition::attribute_definition)
        .collect();
    Ok(Box::pin(OwnerAttributes::resolve(
        Owner::new(ticket).with_definitions(definitions),
    ))
    .await?)
}

/// The stored value of `key` (`None` when the ticket has no row for it).
pub(crate) async fn stored(ticket: &Ticket, key: &str) -> Result<Option<Value>, TicketsError> {
    let handle = Box::pin(owner(ticket)).await?;
    if !handle.has(key).await? {
        return Ok(None);
    }
    Ok(Some(handle.get(key).await?.to_json()))
}

/// Whether the ticket's state defers required fields.
pub(crate) fn deferred(ticket: &Ticket) -> bool {
    deferred_in(ticket.status.as_deref())
}

/// Whether `state` defers the required fields (`TICKETS_FIELDS_DEFER_REQUIRED_IN`).
pub(crate) fn deferred_in(state: Option<&str>) -> bool {
    let Some(state) = state else {
        return false;
    };
    defer_states().iter().any(|deferred| deferred == state)
}

/// The states that defer required fields.
pub(crate) fn defer_states() -> Vec<String> {
    TicketsConfig::current().defer_required_in().unwrap_or_default()
}

/// Whether a move from `from` to `to` leaves a deferred state for one that is not.
pub(crate) fn leaving(from: Option<&str>, to: &str) -> bool {
    deferred_in(from) && !deferred_in(Some(to))
}

fn flat(key: &str) -> String {
    format!("fields__{key}")
}

fn rekey(errors: &ValidationError) -> TicketsError {
    match errors {
        ValidationError::Invalid(found) => {
            let mut keyed = FieldErrors::new();
            for (name, messages) in found.errors() {
                let rest = name.strip_prefix("fields__").unwrap_or(name);
                keyed.insert(format!("fields.{rest}"), messages.clone());
            }
            TicketsError::Validation(keyed)
        }
        ValidationError::Failed(error) => TicketsError::lift(error.clone()),
    }
}

/// Validates `values` against the definitions (errors keyed `fields.<key>`).
pub(crate) async fn validate(
    values: &IndexMap<String, Value>,
    fields: &IndexMap<String, FieldDefinition>,
    defer_required: bool,
) -> Result<(), TicketsError> {
    let mut checks = Rules::new();
    let mut input = Map::new();
    for (key, value) in values {
        let Some(field) = fields.get(key) else {
            continue;
        };
        let name = flat(key);
        checks = field.add_rules(checks, &name, value, defer_required);
        input.insert(name, value.clone());
    }
    checks.validate(&input).await.map_err(|errors| rekey(&errors))
}

/// Whether `actor` writes as an agent (or the system: no actor).
async fn limited(ticket: &Ticket, actor: Option<&ModelRef>) -> bool {
    match actor {
        Some(actor) => !visibility::is_agent_for(Some(actor), ticket).await,
        None => false,
    }
}

/// Writes custom field values (the PHP `WriteFieldValuesAction::execute`): only keys of the
/// ticket's field set; a non-agent writer only `requester_editable` fields; every value
/// validated; a null clears. Returns the keys written.
pub(crate) async fn write(
    ticket: &Ticket,
    values: &IndexMap<String, Value>,
    actor: Option<&ModelRef>,
    defer_required: bool,
) -> Result<Vec<String>, TicketsError> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let defer_required = defer_required || deferred(ticket);
    let fields = Box::pin(for_ticket(ticket)).await?;
    let limited = Box::pin(limited(ticket, actor)).await;
    for key in values.keys() {
        let field = fields
            .get(key)
            .ok_or_else(|| TicketsError::FieldUnknown { key: key.clone() })?;
        if limited && !field.requester_editable {
            return Err(TicketsError::FieldNotEditable { key: field.key.clone() });
        }
    }
    Box::pin(validate(values, &fields, defer_required)).await?;
    let handle = Box::pin(owner(ticket)).await?;
    let set: Vec<attributes_for_rust_laravel::AttributeData> = values
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(key, value)| attributes_for_rust_laravel::AttributeData::new(key.clone(), AttributeValue::from(value)))
        .collect();
    if !set.is_empty() {
        handle.set_many(set).await?;
    }
    let cleared: Vec<String> = values
        .iter()
        .filter(|(_, value)| value.is_null())
        .map(|(key, _)| key.clone())
        .collect();
    if !cleared.is_empty() {
        handle.forget(cleared).await?;
    }
    Ok(values.keys().cloned().collect())
}

/// Fills the defaults the ticket has no value for, as the system (at creation).
pub(crate) async fn apply_defaults(ticket: &Ticket) -> Result<(), TicketsError> {
    let handle = Box::pin(owner(ticket)).await?;
    let mut defaults = IndexMap::new();
    for field in Box::pin(for_ticket(ticket)).await?.values() {
        if let Some(default) = &field.default
            && !handle.has(&field.key).await?
        {
            defaults.insert(field.key.clone(), default.clone());
        }
    }
    Box::pin(write(ticket, &defaults, None, false)).await.map(|_| ())
}

/// The required fields the ticket holds no value for, of those `actor` owes (an agent or the
/// system owes every one; a requester the `requester_editable` ones).
pub(crate) async fn missing_required(
    ticket: &Ticket,
    actor: Option<&ModelRef>,
) -> Result<IndexMap<String, FieldDefinition>, TicketsError> {
    let limited = Box::pin(limited(ticket, actor)).await;
    let handle = Box::pin(owner(ticket)).await?;
    let mut missing = IndexMap::new();
    for field in Box::pin(for_ticket(ticket)).await?.into_values() {
        if limited && !field.requester_editable {
            continue;
        }
        if field.required && handle.get(&field.key).await?.is_null() {
            missing.insert(field.key.clone(), field);
        }
    }
    Ok(missing)
}

/// Refuses a ticket that misses a required value `actor` owes (errors keyed `fields.<key>`).
pub(crate) async fn assert_required(ticket: &Ticket, actor: Option<&ModelRef>) -> Result<(), TicketsError> {
    let missing = Box::pin(missing_required(ticket, actor)).await?;
    if missing.is_empty() {
        return Ok(());
    }
    let values: IndexMap<String, Value> = missing.keys().map(|key| (key.clone(), Value::Null)).collect();
    Box::pin(validate(&values, &missing, false)).await
}

/// The field values the ticket holds, by key (only fields of its set with a stored row).
pub(crate) async fn all(ticket: &Ticket) -> Result<IndexMap<String, Value>, TicketsError> {
    let handle = Box::pin(owner(ticket)).await?;
    let mut values = IndexMap::new();
    for key in Box::pin(for_ticket(ticket)).await?.keys() {
        if handle.has(key).await? {
            values.insert(key.clone(), handle.get(key).await?.to_json());
        }
    }
    Ok(values)
}

/// The type rules a field of `kind` always carries.
pub(crate) const fn type_rule_names(kind: FieldType) -> &'static [&'static str] {
    match kind {
        FieldType::Text => &["string", "max:255"],
        FieldType::Textarea => &["string", "max:65535"],
        FieldType::Email => &["string", "email"],
        FieldType::Url => &["string", "url"],
        FieldType::Number => &["integer"],
        FieldType::Decimal => &["numeric"],
        FieldType::Boolean => &["boolean"],
        FieldType::Date | FieldType::DateTime => &["date"],
        FieldType::Select => &["string"],
        FieldType::Multiselect => &["array"],
    }
}
