//! The JSON shapes the API answers with (the PHP `Http\Resources`). No class name goes over
//! the wire: a host party shows as the alias of its type, as far as the viewer may know its
//! key and name.

use comments_for_rust_laravel::Comment;
use enums_for_rust_laravel::Helpers as _;
use laravel::model::Model;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::{Media, TemporaryUrlOptions};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value, json};
use translatable_for_rust_laravel::Translations;

use crate::data::TicketLinkView;
use crate::enums::TicketChannel;
use crate::error::TicketsError;
use crate::lifecycle::TicketState;
use crate::models::{Ticket, TicketActivity, TicketCategory, TicketField, TicketGuest, TicketTag};
use crate::parties::{self, Kind};
use crate::priorities::Priorities;
use crate::support::{attachments, comments, dates, fields, guests, text, visibility};

/// How long an attachment URL lives.
pub const LIFETIME_MINUTES: i64 = 5;

/// The guest link a guest viewer came in on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GuestLink {
    pub(crate) version: i64,
    pub(crate) expires: laravel::time::Timestamp,
}

/// Who is looking (the PHP `Viewer`): a signed-in user (an agent or not) or a guest on a
/// signed link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Viewer {
    /// The viewer.
    pub model: ModelRef,
    agent: bool,
    /// Whether the viewer came in on a guest link.
    pub guest: bool,
    /// The guest link's access version and expiry, for the guest attachment URLs.
    pub(crate) guest_link: Option<GuestLink>,
}

impl Viewer {
    /// A signed-in user (agent when the agent ability allows it).
    pub async fn user(user: ModelRef) -> Self {
        let agent = Box::pin(crate::authorization::is_agent(Some(&user))).await;
        Self {
            model: user,
            agent,
            guest: false,
            guest_link: None,
        }
    }

    /// A guest on a signed link.
    #[must_use]
    pub fn guest(guest: &TicketGuest) -> Self {
        Self {
            model: ModelRef::new(<TicketGuest as Model>::META.morph, guest.id),
            agent: false,
            guest: true,
            guest_link: None,
        }
    }

    /// Whether the viewer holds the agent ability.
    #[must_use]
    pub const fn is_agent(&self) -> bool {
        self.agent
    }

    /// Whether the viewer is an agent the agent scope lets work on `ticket`.
    pub async fn is_agent_on(&self, ticket: &Ticket) -> bool {
        self.agent && Box::pin(visibility::is_agent_for(Some(&self.model), ticket)).await
    }

    /// Whether `reference` is the viewer.
    #[must_use]
    pub fn is(&self, reference: &ModelRef) -> bool {
        reference.kind == self.model.kind && {
            let canonical = crate::keys::ref_json(&reference.id);
            !canonical.is_null() && canonical == crate::keys::ref_json(&self.model.id)
        }
    }
}

fn date(at: Option<Timestamp>) -> Value {
    json!(dates::iso_option(at))
}

fn guest_morph() -> &'static str {
    <TicketGuest as Model>::META.morph
}

/// A person (requester, assignee, author, watcher) as the viewer may see it.
pub async fn person(reference: Option<&ModelRef>, viewer: &Viewer, agent: bool) -> Value {
    let Some(reference) = reference else {
        return Value::Null;
    };
    // A row that is gone (a deleted host row, a trashed guest) renders as null, as PHP's
    // `morphTo` does. A type the registry doesn't know can't be checked and renders as before.
    if parties::is_known(reference) && Box::pin(parties::load(reference)).await.ok().flatten().is_none() {
        return Value::Null;
    }
    let alias = parties::person_alias(reference);
    let guest = reference.kind == guest_morph();
    if agent {
        let mut data = Map::new();
        data.insert("type".to_owned(), json!(alias));
        data.insert("id".to_owned(), crate::keys::ref_json(&reference.id));
        data.insert(
            "name".to_owned(),
            json!(Box::pin(parties::display_name(reference)).await),
        );
        if guest
            && let Some(id) = crate::keys::ticket(&reference.id)
            && let Ok(Some(row)) = TicketGuest::query().filter(TicketGuest::kept()).find(id).await
        {
            data.insert("guest".to_owned(), Box::pin(guest_fields(&row)).await);
        }
        return Value::Object(data);
    }
    let private = guest && !viewer.is(reference);
    let name = if private {
        None
    } else {
        Box::pin(parties::display_name(reference)).await
    };
    json!({"type": alias, "name": name})
}

/// The requester: everyone but an agent learns only its type, unless it is themselves.
pub async fn requester(reference: &ModelRef, viewer: &Viewer, agent: bool) -> Value {
    if agent || viewer.is(reference) {
        return Box::pin(person(Some(reference), viewer, agent)).await;
    }
    json!({"type": parties::person_alias(reference)})
}

/// A project: its alias and key.
#[must_use]
pub fn project(kind: Option<&str>, id: Option<crate::HostKey>) -> Value {
    match (kind, id) {
        (Some(kind), Some(id)) => {
            let reference = ModelRef::new(kind.to_owned(), crate::keys::host_ref(&id));
            json!({"type": parties::alias_for(Kind::Projects, &reference), "id": crate::keys::host_json(&id)})
        }
        _ => Value::Null,
    }
}

/// A status with its label, category and colour.
#[must_use]
pub fn state(value: Option<&str>) -> Value {
    let Some(value) = value else {
        return Value::Null;
    };
    match TicketState::of(value) {
        Some(state) => json!({
            "value": value,
            "label": state.label(),
            "category": state.category().as_str(),
            "color": state.color(),
        }),
        None => json!({"value": value, "label": value, "category": null, "color": null}),
    }
}

/// The stored priority with its label, weight and colour; one the configured set no longer has
/// keeps its value and loses the rest.
pub async fn priority(value: &str) -> Value {
    let priorities = Box::pin(Priorities::current()).await;
    match priorities.get(value) {
        Some(priority) => json!({
            "value": value,
            "label": priority.label(),
            "weight": priority.weight,
            "color": priority.color,
        }),
        None => json!({"value": value, "label": null, "weight": 0, "color": null}),
    }
}

/// A channel with its label and colour (a host channel: its published label, else its value).
#[must_use]
pub fn channel(value: Option<&str>) -> Value {
    let Some(value) = value else {
        return Value::Null;
    };
    if let Some(channel) = TicketChannel::parse(value) {
        return json!({"value": value, "label": channel.label(), "color": channel.color()});
    }
    let key = format!("tickets::enums.ticket_channel.{value}");
    let label = if value.contains('.') {
        None
    } else {
        Some(package_toolkit_for_rust_laravel::translation::trans(&key))
    };
    let label = label
        .filter(|label| label != &key && !label.is_empty())
        .unwrap_or_else(|| value.to_owned());
    json!({"value": value, "label": label, "color": null})
}

/// A ticket as the viewer may see it; `detailed` adds the field values and the attachments.
///
/// # Errors
///
/// A database error.
pub async fn ticket(ticket: &Ticket, viewer: &Viewer, detailed: bool) -> Result<Value, TicketsError> {
    let agent = viewer.is_agent_on(ticket).await;
    let category = match ticket.category_id {
        Some(id) => TicketCategory::query().filter(TicketCategory::kept()).find(id).await?,
        None => None,
    };
    let merged_into = match ticket.merged_into_id {
        Some(id) => Ticket::query().find(id).await?.map(|target| target.reference),
        None => None,
    };
    // Counted in the database (the PHP `withCount`), never loaded.
    let mut thread = comments_for_rust_laravel::for_subject(&ticket.reference_ref()).builder()?;
    if !agent {
        thread = comments::published(thread);
    }
    let count = thread.count().await?;
    let mut data = Map::new();
    data.insert("reference".to_owned(), json!(ticket.reference));
    data.insert("number".to_owned(), json!(ticket.number));
    data.insert("subject".to_owned(), json!(ticket.subject));
    data.insert("description".to_owned(), json!(ticket.description));
    data.insert("status".to_owned(), state(ticket.status.as_deref()));
    data.insert("priority".to_owned(), Box::pin(priority(&ticket.priority)).await);
    data.insert(
        "category".to_owned(),
        category.map_or(
            Value::Null,
            |category| json!({"id": category.id, "name": text::translated(&category.name), "slug": category.slug}),
        ),
    );
    data.insert(
        "project".to_owned(),
        project(ticket.project_type.as_deref(), ticket.project_id),
    );
    data.insert(
        "requester".to_owned(),
        Box::pin(requester(&ticket.requester(), viewer, agent)).await,
    );
    data.insert(
        "assignee".to_owned(),
        Box::pin(person(ticket.assignee().as_ref(), viewer, agent)).await,
    );
    data.insert("channel".to_owned(), channel(Some(&ticket.channel)));
    data.insert("due_at".to_owned(), date(ticket.due_at));
    data.insert("resolved_at".to_owned(), date(ticket.resolved_at));
    data.insert("closed_at".to_owned(), date(ticket.closed_at));
    data.insert("merged_into".to_owned(), json!(merged_into));
    data.insert("messages_count".to_owned(), json!(count));
    data.insert("created_at".to_owned(), date(ticket.created_at));
    data.insert("updated_at".to_owned(), date(ticket.updated_at));
    if agent {
        data.insert("assigned_at".to_owned(), date(ticket.assigned_at));
        data.insert("first_responded_at".to_owned(), date(ticket.first_responded_at));
        data.insert("last_activity_at".to_owned(), date(ticket.last_activity_at));
        let tags: Vec<Value> = crate::support::tagging::of(ticket.id)
            .await?
            .iter()
            .map(|tag| json!({"name": tag.name, "slug": tag.slug, "color": tag.color}))
            .collect();
        data.insert("tags".to_owned(), Value::Array(tags));
    }
    if detailed {
        data.insert("fields".to_owned(), Box::pin(field_values(ticket, agent)).await?);
        let mut files = Vec::new();
        for media in Box::pin(attachments::all(ticket)).await? {
            files.push(Box::pin(attachment(&media, viewer, ticket)).await);
        }
        data.insert("attachments".to_owned(), Value::Array(files));
    }
    Ok(Value::Object(data))
}

/// The values of the ticket's own fields: every one for an agent, the requester-visible ones
/// for everyone else.
///
/// # Errors
///
/// A database error.
pub async fn field_values(ticket: &Ticket, agent: bool) -> Result<Value, TicketsError> {
    let mut values = Vec::new();
    for field in Box::pin(fields::for_ticket(ticket)).await?.into_values() {
        if !agent && !field.requester_visible {
            continue;
        }
        let value = Box::pin(fields::stored(ticket, &field.key))
            .await?
            .unwrap_or(Value::Null);
        values.push(json!({
            "key": field.key,
            "label": field.label_text(),
            "type": field.kind.as_str(),
            "value": value,
        }));
    }
    Ok(Value::Array(values))
}

/// One attachment: a short-lived URL, or the signed guest route for a guest.
pub async fn attachment(media: &Media, viewer: &Viewer, ticket: &Ticket) -> Value {
    let url = if viewer.guest {
        crate::http::guest::attachment_url(ticket, viewer, &media.uuid.to_string()).ok()
    } else {
        let expiry = laravel::time::Moment::from(
            dates::now()
                .checked_add(laravel::time::SignedDuration::from_mins(LIFETIME_MINUTES))
                .unwrap_or_else(|_| dates::now()),
        );
        match Box::pin(media_library_for_rust_laravel::media_library()).await {
            Ok(library) => library
                .temporary_url(media, "", Some(expiry), TemporaryUrlOptions::default())
                .await
                .ok(),
            Err(_) => None,
        }
    };
    json!({
        "id": media.uuid.to_string(),
        "name": media.file_name,
        "mime_type": media.mime_type,
        "size": media.size,
        "url": url,
        "created_at": date(media.created_at),
    })
}

/// One message of the conversation.
pub async fn comment(comment: &Comment, ticket: &Ticket, viewer: &Viewer) -> Value {
    let agent = viewer.is_agent_on(ticket).await;
    let author = comment
        .actor_type
        .clone()
        .zip(comment.actor_id)
        .map(|(kind, id)| ModelRef::new(kind, id));
    let channel_value = comment
        .meta_value(&format!("{}.channel", comments::META))
        .and_then(|value| value.as_str().map(str::to_owned));
    let mut data = Map::new();
    data.insert("id".to_owned(), json!(comment.id));
    data.insert("body".to_owned(), json!(comment.comment));
    data.insert(
        "role".to_owned(),
        json!(comments::role(comment).map(super::enums::AuthorRole::as_str)),
    );
    data.insert(
        "author".to_owned(),
        Box::pin(person(author.as_ref(), viewer, agent)).await,
    );
    data.insert("channel".to_owned(), channel(channel_value.as_deref()));
    if agent {
        data.insert("internal".to_owned(), json!(comments::is_internal(comment)));
        data.insert("status".to_owned(), json!(comment.status));
    }
    let mut files = Vec::new();
    for media in Box::pin(attachments::of_comment(comment)).await.unwrap_or_default() {
        files.push(Box::pin(attachment(&media, viewer, ticket)).await);
    }
    data.insert("attachments".to_owned(), Value::Array(files));
    data.insert("created_at".to_owned(), date(comment.created_at));
    data.insert("updated_at".to_owned(), date(comment.updated_at));
    Value::Object(data)
}

/// One activity entry; every `{type, id}` in the properties shows its alias, the key kept for
/// an agent only.
pub async fn activity(entry: &TicketActivity, ticket: &Ticket, viewer: &Viewer) -> Value {
    let agent = viewer.is_agent_on(ticket).await;
    let actor = entry
        .actor_type
        .clone()
        .zip(entry.actor_id)
        .map(|(kind, id)| ModelRef::new(kind, id));
    let mut data = Map::new();
    data.insert("id".to_owned(), json!(entry.id));
    data.insert("type".to_owned(), json!(entry.kind.as_str()));
    data.insert("label".to_owned(), json!(entry.kind.label()));
    data.insert("system".to_owned(), json!(entry.is_system));
    data.insert(
        "actor".to_owned(),
        Box::pin(person(actor.as_ref(), viewer, agent)).await,
    );
    if agent {
        data.insert("visibility".to_owned(), json!(entry.visibility.as_str()));
    }
    let properties = entry.properties.clone().unwrap_or_else(|| Value::Array(Vec::new()));
    data.insert("properties".to_owned(), aliased(properties, agent));
    data.insert("occurred_at".to_owned(), json!(dates::iso(entry.occurred_at)));
    Value::Object(data)
}

fn aliased(value: Value, keep_keys: bool) -> Value {
    match value {
        Value::Object(map) => {
            if map.len() == 2
                && map.contains_key("id")
                && let Some(Value::String(morph)) = map.get("type")
            {
                let reference = ModelRef::new(morph.clone(), 0);
                let alias = parties::person_alias(&reference);
                return if keep_keys {
                    json!({"type": alias, "id": map.get("id").cloned().unwrap_or(Value::Null)})
                } else {
                    json!({"type": alias})
                };
            }
            Value::Object(
                map.into_iter()
                    .map(|(key, value)| (key, aliased(value, keep_keys)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(|item| aliased(item, keep_keys)).collect()),
        other => other,
    }
}

fn translations(value: Option<&Translations>) -> Value {
    match value {
        Some(value) if value.iter().next().is_some() => json!(value),
        _ => Value::Array(Vec::new()),
    }
}

/// A category; an agent also sees the translations and the defaults. `children` (when given)
/// are rendered nested; a non-agent sees the active ones only.
pub async fn category(category: &TicketCategory, viewer: &Viewer, children: Option<&[crate::CategoryNode]>) -> Value {
    let agent = viewer.is_agent();
    let mut data = Map::new();
    data.insert("id".to_owned(), json!(category.id));
    data.insert("name".to_owned(), json!(text::translated(&category.name)));
    data.insert(
        "description".to_owned(),
        json!(text::translated_option(category.description.as_ref())),
    );
    data.insert("slug".to_owned(), json!(category.slug));
    data.insert("parent_id".to_owned(), json!(category.parent_id));
    data.insert(
        "project".to_owned(),
        project(category.project_type.as_deref(), category.project_id),
    );
    data.insert("position".to_owned(), json!(category.position));
    data.insert("is_active".to_owned(), json!(category.is_active));
    if agent {
        data.insert(
            "translations".to_owned(),
            json!({"name": translations(Some(&category.name)), "description": translations(category.description.as_ref())}),
        );
        let assignee = category
            .default_assignee_type
            .clone()
            .zip(category.default_assignee_id)
            .map(|(kind, id)| ModelRef::new(kind, id));
        data.insert(
            "defaults".to_owned(),
            json!({
                "priority": category.default_priority,
                "assignee": Box::pin(person(assignee.as_ref(), viewer, true)).await,
                "due_in": category.default_due_in,
            }),
        );
    }
    if let Some(children) = children {
        let mut rendered = Vec::new();
        for child in children {
            if agent || child.category.is_active {
                rendered.push(Box::pin(category_node(child, viewer)).await);
            }
        }
        data.insert("children".to_owned(), Value::Array(rendered));
    }
    Value::Object(data)
}

/// A category node with its children.
pub async fn category_node(node: &crate::CategoryNode, viewer: &Viewer) -> Value {
    Box::pin(category(&node.category, viewer, Some(&node.children))).await
}

/// A field definition; an agent also sees its translations, rules, default and switches.
#[must_use]
pub fn field(field: &TicketField, viewer: &Viewer) -> Value {
    let locale = package_toolkit_for_rust_laravel::locale::current();
    let options: Vec<Value> = field
        .option_list()
        .into_iter()
        .map(|option| {
            let label = option
                .label
                .get(&locale)
                .map(str::to_owned)
                .or_else(|| option.label.iter().next().map(|(_, text)| text.to_owned()));
            json!({"value": option.value, "label": label})
        })
        .collect();
    let mut data = Map::new();
    data.insert("id".to_owned(), json!(field.id));
    data.insert("key".to_owned(), json!(field.key));
    data.insert("type".to_owned(), json!(field.kind.as_str()));
    data.insert("label".to_owned(), json!(text::translated(&field.label)));
    data.insert("help".to_owned(), json!(text::translated_option(field.help.as_ref())));
    data.insert("options".to_owned(), Value::Array(options));
    data.insert("required".to_owned(), json!(field.required));
    data.insert("category_id".to_owned(), json!(field.category_id));
    data.insert(
        "project".to_owned(),
        project(field.project_type.as_deref(), field.project_id),
    );
    data.insert("position".to_owned(), json!(field.position));
    if viewer.is_agent() {
        data.insert(
            "translations".to_owned(),
            json!({"label": translations(Some(&field.label)), "help": translations(field.help.as_ref())}),
        );
        data.insert("rules".to_owned(), json!(field.rule_list()));
        data.insert("default".to_owned(), field.default.clone().unwrap_or(Value::Null));
        data.insert("encrypted".to_owned(), json!(field.encrypted));
        data.insert("requester_visible".to_owned(), json!(field.requester_visible));
        data.insert("requester_editable".to_owned(), json!(field.requester_editable));
        data.insert("is_active".to_owned(), json!(field.is_active));
    }
    Value::Object(data)
}

/// A tag.
#[must_use]
pub fn tag(tag: &TicketTag) -> Value {
    json!({
        "id": tag.id,
        "name": tag.name,
        "slug": tag.slug,
        "color": tag.color,
        "project": project(tag.project_type.as_deref(), tag.project_id),
    })
}

/// A guest's contact fields, by name.
pub async fn guest_fields(guest: &TicketGuest) -> Value {
    Value::Object(Box::pin(guests::all(guest)).await.into_iter().collect())
}

/// A guest: an agent sees its key, name and fields; the guest its own name; anyone else
/// nothing but the type.
pub async fn guest(guest: &TicketGuest, viewer: &Viewer) -> Value {
    let reference = ModelRef::new(guest_morph(), guest.id);
    if viewer.is_agent() {
        return json!({
            "type": "guest",
            "id": guest.id,
            "name": Box::pin(guests::display_name(guest)).await,
            "fields": Box::pin(guest_fields(guest)).await,
        });
    }
    let name = if viewer.is(&reference) {
        Box::pin(guests::display_name(guest)).await
    } else {
        None
    };
    json!({"type": "guest", "name": name})
}

/// A link as seen from a ticket; the other ticket shows in full only to someone who may view it.
pub async fn link(view: &TicketLinkView, viewer: &Viewer) -> Value {
    let visible = Box::pin(visibility::can_view(Some(&viewer.model), &view.ticket)).await;
    json!({
        "id": view.link,
        "type": view.kind.as_str(),
        "label": view.label,
        "direction": view.direction,
        "ticket": if visible {
            json!({"reference": view.ticket.reference, "subject": view.ticket.subject, "status": state(view.ticket.status.as_deref())})
        } else {
            json!({"reference": view.ticket.reference})
        },
    })
}
