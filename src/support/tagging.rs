//! The ticket ↔ tag pivot (the PHP `ChangeTicketTagsAction` + `ResolveTagsAction`).

use indexmap::IndexMap;
use laravel::db::{self, Values};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::config::TicketsConfig;
use crate::data::{TagData, TagInput};
use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::{TicketTagged, TicketUntagged};
use crate::models::{Ticket, TicketTag};

/// A project scope: `(project_type, project_id)`.
pub(crate) type Scope<'a> = (Option<&'a str>, Option<crate::keys::HostKey>);

/// The scope of a ticket.
pub(crate) fn scope(ticket: &Ticket) -> Scope<'_> {
    (ticket.project_type.as_deref(), ticket.project_id)
}

/// The pivot table.
pub(crate) const PIVOT: &str = "ticket_tag";

/// The keys of the live tags on the ticket.
pub(crate) async fn current(ticket_id: crate::keys::TicketId) -> Result<Vec<i64>, TicketsError> {
    Ok(Box::pin(of(ticket_id)).await?.iter().map(|tag| tag.id).collect())
}

/// The live tags on the ticket, by pivot order.
pub(crate) async fn of(ticket_id: crate::keys::TicketId) -> Result<Vec<TicketTag>, TicketsError> {
    let keys: Vec<i64> = db::table(PIVOT)
        .filter(db::col("ticket_id").eq(ticket_id))
        .order_by(db::col("created_at").asc())
        .pluck::<i64>("ticket_tag_id")
        .await?;
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    let tags = TicketTag::query()
        .filter(TicketTag::id.is_in(keys.clone()))
        .filter(TicketTag::kept())
        .get()
        .await?;
    Ok(keys
        .iter()
        .filter_map(|key| tags.iter().find(|tag| tag.id == *key).cloned())
        .collect())
}

/// Resolves names and rows to live tags of the ticket's scope (by key, input order).
pub(crate) async fn resolve(
    ticket: Scope<'_>,
    tags: &[TagInput],
    create: bool,
) -> Result<IndexMap<i64, TicketTag>, TicketsError> {
    if tags.iter().any(|tag| matches!(tag, TagInput::Name(_))) {
        Box::pin(super::locks::advisory(super::locks::TAGS)).await?;
    }
    let mut resolved = IndexMap::new();
    for tag in tags {
        let found = match tag {
            TagInput::Tag(tag) => Some(Box::pin(live(tag, ticket)).await?),
            TagInput::Name(name) => Box::pin(named(name, ticket, create)).await?,
        };
        if let Some(found) = found {
            resolved.insert(found.id, found);
        }
    }
    Ok(resolved)
}

async fn live(tag: &TicketTag, ticket: Scope<'_>) -> Result<TicketTag, TicketsError> {
    let stored = TicketTag::query().find(tag.id).await?;
    match stored {
        Some(stored) if !stored.trashed() && super::tags::fits(&stored, ticket) => Ok(stored),
        _ => Err(TicketsError::InvalidTag {
            key_message: "tag.project_mismatch",
            value: tag.name.clone(),
        }),
    }
}

async fn named(name: &str, ticket: Scope<'_>, create: bool) -> Result<Option<TicketTag>, TicketsError> {
    let name = super::tags::name(name)?;
    let mut candidates = Vec::new();
    if ticket.0.is_some() {
        candidates.push(Box::pin(super::tags::find(&name, ticket.0, ticket.1)).await?);
    }
    candidates.push(Box::pin(super::tags::find(&name, None, None)).await?);
    // A live tag first: the project's, then the global one. A deleted one never shadows a live
    // one; it comes back (through the create) only when no live tag has the name.
    if let Some(found) = candidates.into_iter().flatten().find(|found| !found.trashed()) {
        return Ok(Some(found));
    }
    if !create {
        return Ok(None);
    }
    if !TicketsConfig::current().tags_free_form.0 {
        return Err(TicketsError::InvalidTag {
            key_message: "tag.unknown",
            value: name,
        });
    }
    let data = TagData {
        name,
        color: None,
        project: ticket.0.zip(ticket.1).map(|(kind, id)| ModelRef::new(kind, id)),
    };
    Ok(Some(
        Box::pin(crate::actions::tags::create_tag::store(data, true)).await?,
    ))
}

/// Attaches `add` and detaches `remove` (only real changes), recording one activity entry and
/// the tag events.
pub(crate) async fn change(
    ticket: &mut Ticket,
    add: IndexMap<i64, TicketTag>,
    remove: IndexMap<i64, TicketTag>,
    actor: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    *ticket = Box::pin(super::locks::ticket(ticket.id, false)).await?;
    let on = Box::pin(current(ticket.id)).await?;
    let add: Vec<TicketTag> = add.into_values().filter(|tag| !on.contains(&tag.id)).collect();
    let remove: Vec<TicketTag> = remove.into_values().filter(|tag| on.contains(&tag.id)).collect();
    if add.is_empty() && remove.is_empty() {
        return Ok(());
    }
    let now = super::dates::now();
    for tag in &add {
        db::table(PIVOT)
            .insert(
                Values::new()
                    .set("ticket_id", ticket.id)
                    .set("ticket_tag_id", tag.id)
                    .set("created_at", now),
            )
            .await?;
    }
    if !remove.is_empty() {
        db::table(PIVOT)
            .filter(db::col("ticket_id").eq(ticket.id))
            .filter(db::col("ticket_tag_id").is_in(remove.iter().map(|tag| tag.id).collect::<Vec<_>>()))
            .delete()
            .await?;
    }
    let slugs = |tags: &[TicketTag]| Value::from(tags.iter().map(|tag| tag.slug.clone()).collect::<Vec<_>>());
    super::activity::record(
        ticket,
        if add.is_empty() {
            ActivityType::Untagged
        } else {
            ActivityType::Tagged
        },
        actor,
        super::activity::props([("added", slugs(&add)), ("removed", slugs(&remove))]),
        system,
        None,
    )
    .await?;
    if !add.is_empty() {
        super::outbox::record(TicketTagged {
            ticket: ticket.clone(),
            tags: add,
            actor: actor.cloned(),
        })
        .await?;
    }
    if !remove.is_empty() {
        super::outbox::record(TicketUntagged {
            ticket: ticket.clone(),
            tags: remove,
            actor: actor.cloned(),
        })
        .await?;
    }
    Ok(())
}
