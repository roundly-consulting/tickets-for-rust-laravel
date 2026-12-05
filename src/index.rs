//! The ticket list the API answers `GET tickets` with (the PHP `TicketIndexQuery`): allow-listed
//! filters and sorts from the query string, narrowed to what the viewer may see.
//!
//! ```text
//! ?filter[status]=open,pending&filter[assignee]=me&filter[fields.serial]=SN-1&sort=-priority,number
//! ```

use indexmap::IndexMap;
use laravel::db::{self, Builder, Condition, Raw};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use query_builder_for_rust_laravel::{
    AllowedFilter, AllowedSort, FilterInput, QueryBuilder, QueryBuilderRequest, Sort, SortDirection,
};

use crate::enums::{FieldType, StatusCategory};
use crate::error::{TicketsError, message};
use crate::models::{Ticket, TicketField};
use crate::parties::{self, Kind, int_key};
use crate::resources::Viewer;
use crate::scopes;
use crate::support::{dates, visibility};

/// The filters every viewer may use, in their declaration order.
const FILTERS: [&str; 17] = [
    "status",
    "status_category",
    "priority",
    "category",
    "category_descendants",
    "assignee",
    "requester",
    "project",
    "watching",
    "overdue",
    "due_from",
    "due_to",
    "created_from",
    "created_to",
    "channel",
    "merged",
    "search",
];

/// The ticket list `raw_query` asks for, as `viewer` may see it; `manage` adds the
/// `filter[trashed]=with|only` toggle (soft-deleted tickets are hidden otherwise).
///
/// # Errors
///
/// [`TicketsError::Query`] for a filter or sort the allow-list doesn't hold,
/// [`TicketsError::Validation`] for a date that doesn't parse, [`TicketsError::UnknownAlias`],
/// [`TicketsError::FieldUnknown`] or [`TicketsError::FieldNotFilterable`], or a database error.
pub async fn tickets(raw_query: &str, viewer: &Viewer, manage: bool) -> Result<Builder<Ticket>, TicketsError> {
    let request = QueryBuilderRequest::parse(raw_query);
    let agent = viewer.is_agent();
    let fields = Box::pin(field_filters(agent)).await?;
    let mut names: Vec<String> = FILTERS.iter().map(|name| (*name).to_owned()).collect();
    if agent {
        names.push("tag".to_owned());
    }
    for (key, field) in &fields {
        names.push(format!("fields.{key}"));
        if field.ranged {
            names.push(format!("fields.{key}.from"));
            names.push(format!("fields.{key}.to"));
        }
    }
    if manage {
        names.push("trashed".to_owned());
    }
    // An unknown filter answers first, as the PHP allow-list does before any filter runs. In
    // query-builder's `ignore` mode it is dropped, and the list stays scoped as always.
    if request.filter_keys().iter().any(|key| !names.contains(key)) {
        let noop: Vec<AllowedFilter<Ticket>> = names
            .iter()
            .map(|name| AllowedFilter::callback(name.clone(), |query, _, _| query))
            .collect();
        if let Err(error) = QueryBuilder::from_query_string(Ticket::query(), raw_query)
            .allowed_filters(noop)
            .build()
        {
            return Err(TicketsError::Query(error));
        }
    }
    let mut filters: Vec<AllowedFilter<Ticket>> = Vec::new();
    for name in &names {
        if name == "trashed" {
            filters.push(AllowedFilter::trashed());
            continue;
        }
        let condition = match request.filter(name) {
            Some(value) => Box::pin(condition(name, &value, &request, viewer, &fields)).await?,
            None => None,
        };
        filters.push(AllowedFilter::callback(
            name.clone(),
            move |query, _, _| match &condition {
                Some(condition) => query.filter(condition.clone()),
                None => query,
            },
        ));
    }
    let mut sorts: Vec<AllowedSort<Ticket>> = ["created_at", "updated_at", "due_at", "number"]
        .into_iter()
        .map(AllowedSort::field)
        .collect();
    sorts.push(AllowedSort::custom(
        "priority",
        RawSort(Box::pin(scopes::priority_weight()).await),
    ));
    if agent {
        sorts.push(AllowedSort::custom(
            "last_activity_at",
            LastActivitySort(Box::pin(visibility::agent_tickets(&viewer.model)).await),
        ));
    }
    let query = QueryBuilder::from_query_string(Ticket::query(), raw_query)
        .allowed_filters(filters)
        .allowed_sorts(sorts)
        .default_sort(if agent { "-last_activity_at" } else { "-created_at" })
        .build()
        .map_err(TicketsError::Query)?
        .filter(Box::pin(scopes::visible_to(&viewer.model)).await);
    Ok(if manage { query } else { query.filter(Ticket::kept()) })
}

/// A sort by a precomputed expression.
struct RawSort(Raw);

impl Sort<Ticket> for RawSort {
    fn apply(&self, query: Builder<Ticket>, direction: SortDirection, _property: &str) -> Builder<Ticket> {
        query.order_by(match direction {
            SortDirection::Descending => self.0.clone().desc(),
            SortDirection::Ascending => self.0.clone().asc(),
        })
    }
}

/// The last activity of the tickets the viewer works on as an agent (`Some` holds that scope;
/// `None`: every ticket); for the rest (a ticket the viewer only requested or watches), the last
/// update. As the PHP `LastActivitySort`, the scope is a joined subquery, never an id list, which
/// a large scope would push past the driver's bind limit.
struct LastActivitySort(Option<Condition>);

impl Sort<Ticket> for LastActivitySort {
    fn apply(&self, query: Builder<Ticket>, direction: SortDirection, _property: &str) -> Builder<Ticket> {
        let order = |raw: Raw| match direction {
            SortDirection::Descending => raw.desc(),
            SortDirection::Ascending => raw.asc(),
        };
        let Some(scope) = &self.0 else {
            return query.order_by(order(db::raw!("tickets.last_activity_at")));
        };
        let keys = Ticket::query()
            .filter(scope.clone())
            .select_column(db::raw!("tickets.id as agent_ticket_key"));
        // A model query keeps selecting only the ticket's own columns.
        query
            .left_join(
                db::sub(keys, "agent_tickets"),
                db::col("agent_tickets.agent_ticket_key").eq(db::col("tickets.id")),
            )
            .order_by(order(db::raw!(
                "case when agent_tickets.agent_ticket_key is null then tickets.updated_at else tickets.last_activity_at end"
            )))
    }
}

/// What a field filter knows about its key.
struct FieldFilter {
    ranged: bool,
    agent_only: bool,
}

/// The filterable fields by key: neither encrypted nor multi-select, and for anyone but an agent
/// visible to requesters.
async fn field_filters(agent: bool) -> Result<IndexMap<String, FieldFilter>, TicketsError> {
    let mut grouped: IndexMap<String, Vec<TicketField>> = IndexMap::new();
    for field in TicketField::query()
        .filter(TicketField::is_active.eq(true))
        .filter(TicketField::kept())
        .order_by(TicketField::id.asc())
        .get()
        .await?
    {
        grouped.entry(field.key.clone()).or_default().push(field);
    }
    let ranged = [
        FieldType::Number,
        FieldType::Decimal,
        FieldType::Date,
        FieldType::DateTime,
    ];
    Ok(grouped
        .into_iter()
        .filter(|(_, definitions)| {
            !definitions
                .iter()
                .any(|field| field.encrypted || field.kind == FieldType::Multiselect)
                && (agent || definitions.iter().all(|field| field.requester_visible))
        })
        .map(|(key, definitions)| {
            let filter = FieldFilter {
                ranged: definitions.iter().all(|field| ranged.contains(&field.kind)),
                agent_only: definitions.iter().any(|field| !field.requester_visible),
            };
            (key, filter)
        })
        .collect())
}

/// The trimmed, non-empty values.
fn values(value: &FilterInput) -> Vec<String> {
    value
        .texts()
        .into_iter()
        .map(|item| item.trim().to_owned())
        .filter(|item| !item.is_empty())
        .collect()
}

fn single(value: &FilterInput) -> String {
    values(value).join(",")
}

/// PHP's `FILTER_VALIDATE_BOOLEAN` with `FILTER_NULL_ON_FAILURE`.
fn boolean(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "1" | "true" | "on" | "yes" => Some(true),
        "0" | "false" | "off" | "no" | "" => Some(false),
        _ => None,
    }
}

fn never() -> Condition {
    db::any(Vec::<Condition>::new())
}

/// Narrows to the tickets the viewer works on as an agent (none for anyone else).
async fn as_agent(viewer: &Viewer) -> Condition {
    if !viewer.is_agent() {
        return never();
    }
    visibility::agent_tickets(&viewer.model)
        .await
        .unwrap_or_else(|| db::all(Vec::<Condition>::new()))
}

/// The host row `alias:key` names in `kind`'s list (`None`: no such row).
async fn morph(kind: Kind, value: &str) -> Result<Option<ModelRef>, TicketsError> {
    let unknown = |alias: &str| TicketsError::UnknownAlias {
        kind: kind.as_str().to_owned(),
        alias: alias.to_owned(),
        key: None,
    };
    let Some((alias, key)) = value
        .split_once(':')
        .filter(|(alias, key)| !alias.is_empty() && !key.is_empty())
    else {
        return Err(unknown(value));
    };
    let types = parties::map(kind);
    let party = types.get(alias).ok_or_else(|| unknown(alias))?;
    let Some(id) = int_key(&RefKey::String(key.to_owned())) else {
        return Ok(None);
    };
    Ok(party.find(id).await?.map(|found| found.reference()))
}

fn date(name: &str, value: &FilterInput, upper: bool) -> Result<Condition, TicketsError> {
    let input = single(value);
    let at = if upper && dates::is_whole_day(&input) {
        dates::day_bound(&input, true)
    } else {
        dates::parse(&input)
    }
    .ok_or_else(|| {
        TicketsError::invalid(
            format!("filter.{name}"),
            message("http.invalid_date", &[("filter", name)]),
        )
    })?;
    Ok(match name {
        "due_from" => scopes::due_from(at),
        "due_to" => scopes::due_to(at),
        "created_from" => scopes::created_from(at),
        _ => scopes::created_to(at),
    })
}

/// The condition of the filter `name`, `None` when it narrows nothing.
#[allow(clippy::too_many_lines)] // one arm per PHP filter, in its order
async fn condition(
    name: &str,
    value: &FilterInput,
    request: &QueryBuilderRequest,
    viewer: &Viewer,
    fields: &IndexMap<String, FieldFilter>,
) -> Result<Option<Condition>, TicketsError> {
    let items = values(value);
    let condition = match name {
        "status" => scopes::with_status(&items),
        "status_category" => {
            let categories: Vec<StatusCategory> = items.iter().filter_map(|item| StatusCategory::parse(item)).collect();
            if categories.is_empty() {
                never()
            } else {
                scopes::with_status_category(&categories)
            }
        }
        "priority" => scopes::with_priority(&items),
        "category" => {
            let descendants = request
                .filter("category_descendants")
                .and_then(|raw| raw.as_text().and_then(boolean))
                .unwrap_or(false);
            let mut any = Vec::new();
            for id in items.iter().filter_map(|item| php_int(item)) {
                any.push(Box::pin(scopes::in_category(id, descendants)).await?);
            }
            db::any(any)
        }
        "category_descendants" => return Ok(None),
        "assignee" => {
            let mut any = Vec::new();
            for item in &items {
                match item.as_str() {
                    "none" => any.push(scopes::unassigned()),
                    "me" => any.push(scopes::assigned_to(std::slice::from_ref(&viewer.model))),
                    _ => {
                        if let Some(found) = Box::pin(morph(Kind::Assignables, item)).await? {
                            any.push(scopes::assigned_to(&[found]));
                        }
                    }
                }
            }
            db::any(any)
        }
        "requester" => {
            let mut any = Vec::new();
            for item in &items {
                let (requester, own) = if item == "me" {
                    (viewer.model.clone(), true)
                } else {
                    let Some(found) = Box::pin(morph(Kind::Requesters, item)).await? else {
                        continue;
                    };
                    let own = viewer.is(&found);
                    (found, own)
                };
                // Who requested a ticket is an agent's to know; anyone may ask for themselves.
                let mut one = scopes::requested_by(&requester);
                if !own {
                    one &= Box::pin(as_agent(viewer)).await;
                }
                any.push(one);
            }
            db::any(any)
        }
        "project" => {
            let mut any = Vec::new();
            for item in &items {
                if item == "none" {
                    any.push(scopes::in_project(None));
                } else if let Some(found) = Box::pin(morph(Kind::Projects, item)).await? {
                    any.push(scopes::in_project(Some(&found)));
                }
            }
            db::any(any)
        }
        "watching" => {
            if items == ["me"] {
                scopes::watched_by(&viewer.model)
            } else {
                never()
            }
        }
        "overdue" => match value.as_text().and_then(boolean_strict) {
            Some(true) => scopes::overdue(),
            _ => return Ok(None),
        },
        "due_from" | "created_from" => date(name, value, false)?,
        "due_to" | "created_to" => date(name, value, true)?,
        "channel" => scopes::via_channel(&items),
        "merged" => match value.as_text().and_then(boolean_strict) {
            Some(merged) => scopes::merged(merged),
            None => return Ok(None),
        },
        // A comma is part of the phrase, not a list separator.
        "search" => scopes::search(&items.join(",")),
        "tag" => scopes::tagged_with(&items, &[]) & Box::pin(as_agent(viewer)).await,
        _ => return Box::pin(field(name, value, &items, viewer, fields)).await,
    };
    Ok(Some(condition))
}

/// The query builder's boolean reading (`booleans()`): `true` / `1` and `false` / `0` only.
fn boolean_strict(text: &str) -> Option<bool> {
    match text {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

fn php_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.is_empty()
        || !digits.bytes().all(|byte| byte.is_ascii_digit())
        || (digits.len() > 1 && digits.starts_with('0'))
    {
        return None;
    }
    text.parse().ok()
}

async fn field(
    name: &str,
    value: &FilterInput,
    items: &[String],
    viewer: &Viewer,
    fields: &IndexMap<String, FieldFilter>,
) -> Result<Option<Condition>, TicketsError> {
    let Some(rest) = name.strip_prefix("fields.") else {
        return Ok(None);
    };
    let (key, bound) = match rest.rsplit_once('.') {
        Some((key, bound)) if fields.contains_key(key) && (bound == "from" || bound == "to") => (key, Some(bound)),
        _ => (rest, None),
    };
    let Some(filter) = fields.get(key) else {
        return Ok(None);
    };
    let mut condition = match bound {
        None => {
            let mut any = Vec::new();
            for item in items {
                any.push(Box::pin(scopes::where_field(key, item)).await?);
            }
            db::any(any)
        }
        Some("from") => Box::pin(scopes::where_field_between(key, Some(&single(value)), None)).await?,
        Some(_) => Box::pin(scopes::where_field_between(key, None, Some(&single(value)))).await?,
    };
    // An agent-only field answers only where the viewer works on the ticket as an agent.
    if filter.agent_only {
        condition &= Box::pin(as_agent(viewer)).await;
    }
    Ok(Some(condition))
}
