//! The ticket query conditions (the PHP model scopes): `Ticket::query().filter(scopes::unassigned())`.
//!
//! There are no global scopes: soft-deleted tickets stay in every query until it adds
//! [`Ticket::kept`] (or [`Ticket::only_trashed`]) itself. The manager's `visible_to` and the API's
//! list do.

use attributes_for_rust_laravel::{AttributeValue, HasAttributes};
use laravel::db::{self, Builder, Condition, Raw, col};
use laravel::model::Model;
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::{FieldType, StatusCategory};
use crate::error::TicketsError;
use crate::lifecycle::TicketLifecycle;
use crate::models::{Ticket, TicketField, TicketTag, TicketWatcher};
use crate::parties::int_key;
use crate::priorities::Priorities;
use crate::support::{dates, tagging, tree};

fn never() -> Condition {
    db::any(Vec::<Condition>::new())
}

fn morph_in(kind_column: &'static str, id_column: &'static str, models: &[ModelRef]) -> Condition {
    db::any(models.iter().map(|model| match int_key(&model.id) {
        Some(id) => {
            col(format!("tickets.{kind_column}")).eq(model.kind.clone()) & col(format!("tickets.{id_column}")).eq(id)
        }
        None => never(),
    }))
}

/// Tickets the viewer may see: as an agent (within the agent scope), its requester, or — with
/// `TICKETS_WATCHERS_CAN_VIEW` — a watcher.
pub async fn visible_to(user: &ModelRef) -> Condition {
    Box::pin(crate::support::visibility::constrain(user)).await
}

/// Tickets assigned to any of `assignees` (none: no ticket).
#[must_use]
pub fn assigned_to(assignees: &[ModelRef]) -> Condition {
    morph_in("assignee_type", "assignee_id", assignees)
}

/// Tickets without an assignee.
#[must_use]
pub fn unassigned() -> Condition {
    col("tickets.assignee_type").is_null()
}

/// Tickets `requester` filed.
#[must_use]
pub fn requested_by(requester: &ModelRef) -> Condition {
    morph_in("requester_type", "requester_id", std::slice::from_ref(requester))
}

/// Tickets of `project` (`None`: the global ones).
#[must_use]
pub fn in_project(project: Option<&ModelRef>) -> Condition {
    match project {
        None => col("tickets.project_type").is_null(),
        Some(project) => morph_in("project_type", "project_id", std::slice::from_ref(project)),
    }
}

/// Tickets of the category `id`, with `descendants` of its subtree too.
///
/// # Errors
///
/// A database error.
pub async fn in_category(id: i64, descendants: bool) -> Result<Condition, TicketsError> {
    let mut ids = vec![id];
    if descendants {
        ids.extend(Box::pin(tree::descendant_ids(id)).await?);
    }
    Ok(col("tickets.category_id").is_in(ids))
}

/// Tickets in any of `states`.
#[must_use]
pub fn with_status<S: AsRef<str>>(states: &[S]) -> Condition {
    col("tickets.status").is_in(states.iter().map(|state| state.as_ref().to_owned()).collect::<Vec<_>>())
}

/// Tickets whose state is in any of `categories`.
#[must_use]
pub fn with_status_category(categories: &[StatusCategory]) -> Condition {
    col("tickets.status").is_in(TicketLifecycle::states_in(categories))
}

/// Tickets not yet resolved.
#[must_use]
pub fn unresolved() -> Condition {
    with_status_category(&StatusCategory::unresolved())
}

/// Tickets with any of `priorities`.
#[must_use]
pub fn with_priority<S: AsRef<str>>(priorities: &[S]) -> Condition {
    col("tickets.priority").is_in(
        priorities
            .iter()
            .map(|priority| priority.as_ref().to_owned())
            .collect::<Vec<_>>(),
    )
}

/// Tickets tagged with any of the tags `slugs` or `ids` name (trashed tags excluded).
#[must_use]
pub fn tagged_with(slugs: &[String], ids: &[i64]) -> Condition {
    let tags = db::table(<TicketTag as Model>::META.table)
        .select(["id"])
        .filter(col("deleted_at").is_null())
        .filter(db::any([
            col("slug").is_in(slugs.to_vec()),
            col("id").is_in(ids.to_vec()),
        ]));
    col("tickets.id").is_in(
        db::table(tagging::PIVOT)
            .select(["ticket_id"])
            .filter(col("ticket_tag_id").is_in(tags)),
    )
}

/// Tickets `watcher` watches.
#[must_use]
pub fn watched_by(watcher: &ModelRef) -> Condition {
    let Some(id) = int_key(&watcher.id) else {
        return never();
    };
    col("tickets.id").is_in(
        db::table(<TicketWatcher as Model>::META.table)
            .select(["ticket_id"])
            .filter(col("watcher_type").eq(watcher.kind.clone()))
            .filter(col("watcher_id").eq(id)),
    )
}

/// Tickets due before `at`.
#[must_use]
pub fn due_before(at: Timestamp) -> Condition {
    col("tickets.due_at").lt(at)
}

/// Tickets due after `at`.
#[must_use]
pub fn due_after(at: Timestamp) -> Condition {
    col("tickets.due_at").gt(at)
}

/// Tickets due at or after `at`.
#[must_use]
pub fn due_from(at: Timestamp) -> Condition {
    col("tickets.due_at").ge(at)
}

/// Tickets due at or before `at`.
#[must_use]
pub fn due_to(at: Timestamp) -> Condition {
    col("tickets.due_at").le(at)
}

/// Tickets created at or after `at`.
#[must_use]
pub fn created_from(at: Timestamp) -> Condition {
    col("tickets.created_at").ge(at)
}

/// Tickets created at or before `at`.
#[must_use]
pub fn created_to(at: Timestamp) -> Condition {
    col("tickets.created_at").le(at)
}

/// Tickets that came in on any of `channels`.
#[must_use]
pub fn via_channel<S: AsRef<str>>(channels: &[S]) -> Condition {
    col("tickets.channel").is_in(
        channels
            .iter()
            .map(|channel| channel.as_ref().to_owned())
            .collect::<Vec<_>>(),
    )
}

/// Tickets whose reference is `term` (any case) or whose subject or description contains it
/// (`%` and `_` match themselves). An empty term matches every ticket.
#[must_use]
pub fn search(term: &str) -> Condition {
    let term = term.trim();
    if term.is_empty() {
        return db::all(Vec::<Condition>::new());
    }
    db::any([
        col("tickets.reference").eq(term.to_uppercase()),
        col("tickets.subject").contains(term),
        col("tickets.description").contains(term),
    ])
}

/// Unresolved tickets past their due time.
#[must_use]
pub fn overdue() -> Condition {
    col("tickets.due_at").lt(dates::now()) & unresolved()
}

/// Merged tickets (`false`: those not merged).
#[must_use]
pub fn merged(merged: bool) -> Condition {
    if merged {
        col("tickets.merged_into_id").is_not_null()
    } else {
        col("tickets.merged_into_id").is_null()
    }
}

/// The types the active definitions of `key` have.
///
/// # Errors
///
/// [`TicketsError::FieldUnknown`] for a key no active field has, [`TicketsError::FieldNotFilterable`]
/// for an encrypted or multi-select one.
pub(crate) async fn field_types(key: &str) -> Result<Vec<FieldType>, TicketsError> {
    let fields = TicketField::query()
        .filter(TicketField::key.eq(key.to_owned()))
        .filter(TicketField::is_active.eq(true))
        .filter(TicketField::kept())
        .get()
        .await?;
    if fields.is_empty() {
        return Err(TicketsError::FieldUnknown { key: key.to_owned() });
    }
    if fields.iter().any(|field| field.encrypted) {
        return Err(TicketsError::FieldNotFilterable {
            key_message: "field.encrypted_filter",
            key: key.to_owned(),
        });
    }
    let mut types: Vec<FieldType> = Vec::new();
    for field in fields {
        if !types.contains(&field.kind) {
            types.push(field.kind);
        }
    }
    if types.contains(&FieldType::Multiselect) {
        return Err(not_filterable(key));
    }
    Ok(types)
}

fn not_filterable(key: &str) -> TicketsError {
    TicketsError::FieldNotFilterable {
        key_message: "field.not_filterable",
        key: key.to_owned(),
    }
}

const RANGED: [FieldType; 4] = [
    FieldType::Number,
    FieldType::Decimal,
    FieldType::Date,
    FieldType::DateTime,
];

/// A filter value in a field type (the PHP `FieldFilters::cast`).
fn cast(kind: FieldType, value: &str) -> Option<AttributeValue> {
    match kind {
        FieldType::Number => php_int(value).map(AttributeValue::Int),
        FieldType::Decimal => php_numeric(value).map(AttributeValue::Float),
        FieldType::Boolean => php_bool(value).map(AttributeValue::Bool),
        FieldType::Date | FieldType::DateTime => dates::parse(value)
            .map(|at| at.to_zoned_datetime(laravel::time::tz::TimeZone::UTC))
            .map(AttributeValue::DateTime),
        _ => Some(AttributeValue::String(value.to_owned())),
    }
}

fn php_int(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let digits = trimmed.strip_prefix(['-', '+']).unwrap_or(trimmed);
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    trimmed.parse().ok()
}

fn php_numeric(value: &str) -> Option<f64> {
    let trimmed = value.trim_start();
    if trimmed.is_empty()
        || trimmed.contains(['x', 'X', '_'])
        || trimmed.eq_ignore_ascii_case("inf")
        || trimmed.eq_ignore_ascii_case("nan")
    {
        return None;
    }
    trimmed
        .trim_end()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

fn php_bool(value: &str) -> Option<bool> {
    match value.trim().to_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" | "" => Some(false),
        _ => None,
    }
}

/// Tickets whose field `key` holds `value`, compared in each type the field's definitions have.
///
/// # Errors
///
/// [`TicketsError::FieldUnknown`] or [`TicketsError::FieldNotFilterable`], or a database error.
pub async fn where_field(key: &str, value: &str) -> Result<Condition, TicketsError> {
    let mut any = Vec::new();
    for kind in Box::pin(field_types(key)).await? {
        if let Some(cast) = cast(kind, value) {
            any.push(Box::pin(Ticket::where_attribute(key, cast)).await?);
        }
    }
    Ok(db::any(any))
}

/// Tickets whose field `key` lies within the inclusive bounds (an open side unbounded); a
/// whole-day `to` on a date-time field runs to the end of that day.
///
/// # Errors
///
/// [`TicketsError::FieldUnknown`] or [`TicketsError::FieldNotFilterable`] (also for a field that
/// isn't a number, decimal, date or date-time), or a database error.
pub async fn where_field_between(key: &str, from: Option<&str>, to: Option<&str>) -> Result<Condition, TicketsError> {
    let types = Box::pin(field_types(key)).await?;
    if types.iter().any(|kind| !RANGED.contains(kind)) {
        return Err(not_filterable(key));
    }
    let mut any = Vec::new();
    for kind in types {
        if let Some((low, high)) = bounds(kind, from, to) {
            any.push(Box::pin(Ticket::where_attribute_between(key, low, high)).await?);
        }
    }
    Ok(db::any(any))
}

fn bounds(kind: FieldType, from: Option<&str>, to: Option<&str>) -> Option<(AttributeValue, AttributeValue)> {
    let ranged = |bound: &str| {
        cast(kind, bound).filter(|value| !matches!(value, AttributeValue::Bool(_) | AttributeValue::String(_)))
    };
    let date = |text: &str| {
        dates::parse(text)
            .map(|at| at.to_zoned_datetime(laravel::time::tz::TimeZone::UTC))
            .map(AttributeValue::DateTime)
    };
    let (low, high) = match kind {
        FieldType::Number => (
            from.map_or(Some(AttributeValue::Int(i64::MIN)), ranged),
            to.map_or(Some(AttributeValue::Int(i64::MAX)), ranged),
        ),
        FieldType::Decimal => (
            from.map_or(Some(AttributeValue::Float(-1.0e15)), ranged),
            to.map_or(Some(AttributeValue::Float(1.0e15)), ranged),
        ),
        _ => (
            from.map_or_else(|| date("0001-01-01T00:00:00Z"), ranged),
            match to {
                // PHP's 9999-12-31 23:59:59 lies past the latest instant a Timestamp holds.
                None => Some(AttributeValue::DateTime(
                    Timestamp::MAX.to_zoned_datetime(laravel::time::tz::TimeZone::UTC),
                )),
                Some(text) if kind == FieldType::DateTime && dates::is_whole_day(text) => dates::day_bound(text, true)
                    .map(|at| at.to_zoned_datetime(laravel::time::tz::TimeZone::UTC))
                    .map(AttributeValue::DateTime),
                Some(text) => ranged(text),
            },
        ),
    };
    Some((low?, high?))
}

/// The configured priority weight of each ticket (an unknown priority weighs 0), to order by.
pub async fn priority_weight() -> Raw {
    let priorities = Box::pin(Priorities::current()).await;
    // A CASE over bound values: the builder has no CASE expression, so the raw expression is
    // assembled part by part. The column is fixed and every value is bound.
    let mut sql = Raw::__template();
    sql.__sql("case priority");
    for priority in priorities.all() {
        sql.__sql(" when ");
        sql.__value(priority.value.clone());
        sql.__sql(" then ");
        sql.__value(priority.weight);
    }
    sql.__sql(" else 0 end");
    sql
}

/// `query` ordered by priority weight, `asc` or else `desc`.
pub async fn by_priority(query: Builder<Ticket>, direction: &str) -> Builder<Ticket> {
    let weight = Box::pin(priority_weight()).await;
    query.order_by(if direction.eq_ignore_ascii_case("asc") {
        weight.asc()
    } else {
        weight.desc()
    })
}
