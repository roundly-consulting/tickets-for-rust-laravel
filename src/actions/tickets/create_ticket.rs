//! Files a ticket.

use laravel::model::{Model, create, update};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Value, json};

use crate::config::TicketsConfig;
use crate::data::{CreateTicket as CreateTicketData, Requester};
use crate::enums::{ActivityType, Automation};
use crate::error::{TicketsError, message};
use crate::events::{TicketAssigned, TicketCreated};
use crate::keys;
use crate::models::{Ticket, TicketGuest};
use crate::parties;
use crate::support::{activity, actor, automation, fields, guests, input, locks, outbox, references, tagging, watch};

use super::super::attachments::add_attachment;
use super::super::watchers::add_watcher;

/// Files a ticket (the PHP `CreateTicketAction`): allocates its reference, applies the
/// category defaults, the assignment strategy and the due-date resolver, writes its fields,
/// tags, watchers and attachments, and opens it when it is assigned.
#[derive(Debug, Clone, Copy, Default)]
pub struct CreateTicket;

impl CreateTicket {
    /// Files the ticket.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] for invalid input, [`TicketsError::InvalidProject`],
    /// [`TicketsError::InvalidCategory`], [`TicketsError::InvalidAssignee`] and the field errors.
    // The PHP intake's steps, in order, in one transaction.
    #[allow(clippy::too_many_lines)]
    pub async fn execute(&self, data: CreateTicketData) -> Result<Ticket, TicketsError> {
        let by = actor::resolve(data.actor.clone(), data.system);
        let subject = input::subject(&data.subject)?;
        let channel = input::channel(data.channel.as_deref())?;
        let requester = data
            .requester
            .clone()
            .ok_or_else(|| TicketsError::invalid("requester", message("ticket.requester_required", &[])))?;
        if let Some(project) = &data.project
            && Box::pin(parties::project_prefix(project)).await?.is_none()
        {
            return Err(TicketsError::InvalidProject {
                key_message: "project.not_a_project",
                value: parties::basename(project),
            });
        }
        locks::transaction(async move || {
            // The guest is resolved before the custom fields are written, so a guest error stops
            // the intake carrying guest keys only (`guest.<name>`).
            let requester = Box::pin(requester_ref(&requester)).await?;
            let (project_type, project_id) = references::morph(data.project.as_ref())?;
            let category = match data.category {
                Some(id) => Some(Box::pin(input::category(id, project_type.as_deref(), project_id)).await?),
                None => None,
            };
            let priority = match &data.priority {
                Some(priority) => Box::pin(input::priority(priority)).await?,
                None => Box::pin(input::default_priority(category.as_ref())).await?,
            };
            let requester_id = keys::host_key(&requester)?;
            // Tags first: names take the `lock:tags` advisory row, which comes before every other
            // row this transaction locks.
            let tags = if data.tags.is_empty() {
                indexmap::IndexMap::new()
            } else {
                Box::pin(tagging::resolve(
                    (project_type.as_deref(), project_id),
                    &data.tags,
                    true,
                ))
                .await?
            };
            let allocated = Box::pin(references::allocate(data.project.as_ref())).await?;
            let taken = Ticket::query()
                .filter(Ticket::reference.eq(allocated.reference.clone()))
                .exists()
                .await?;
            if taken {
                return Err(TicketsError::DuplicateReference {
                    reference: allocated.reference,
                });
            }
            let now = crate::support::dates::now();
            let created = create!(Ticket {
                reference: allocated.reference.clone(),
                number: allocated.number,
                sequence_scope: allocated.scope.clone(),
                subject: subject.clone(),
                description: data.description.clone(),
                priority: priority.clone(),
                category_id: category.as_ref().map(|category| category.id),
                requester_type: requester.kind.clone(),
                requester_id: requester_id,
                project_type: project_type.clone(),
                project_id: project_id,
                channel: channel.clone(),
                due_at: data.due_at.map(crate::support::dates::whole_second),
                last_activity_at: Some(now),
                guest_access_version: 1_i64,
                meta: if data.meta.is_empty() {
                    None
                } else {
                    Some(Value::Object(data.meta.clone()))
                },
            })
            .await;
            let mut ticket = match created {
                Ok(ticket) => ticket,
                Err(error) if laravel::db::is_unique_violation(&error) => {
                    return Err(TicketsError::DuplicateReference {
                        reference: allocated.reference,
                    });
                }
                Err(error) => return Err(TicketsError::lift(error)),
            };
            // Lifecycle writes the initial state as the row is created; read it back.
            ticket = Ticket::query().find(ticket.id).await?.unwrap_or(ticket);
            let assignee = Box::pin(apply_assignee_and_due_date(
                &mut ticket,
                data.assignee.as_ref(),
                data.due_at.is_none(),
                now,
            ))
            .await?;
            activity::record(
                &ticket,
                ActivityType::Created,
                by.as_ref(),
                activity::props([("reference", json!(ticket.reference)), ("channel", json!(channel))]),
                data.system,
                None,
            )
            .await?;
            if TicketsConfig::current().auto_watch_requester.0 {
                Box::pin(watch::watch(&ticket, &requester, true)).await?;
            }
            // A ticket filed in a deferred state or with `defer_required_fields` may leave its
            // required fields empty for now.
            let deferred = data.defer_required_fields || fields::deferred(&ticket);
            Box::pin(fields::write(&ticket, &data.fields, by.as_ref(), deferred)).await?;
            Box::pin(fields::apply_defaults(&ticket)).await?;
            if !deferred {
                // Only what the creator may write: an agent-only required field waits for an agent.
                Box::pin(fields::assert_required(&ticket, by.as_ref())).await?;
            }
            if !tags.is_empty() {
                Box::pin(tagging::change(
                    &mut ticket,
                    tags,
                    indexmap::IndexMap::new(),
                    by.as_ref(),
                    data.system,
                ))
                .await?;
            }
            for watcher in &data.watchers {
                Box::pin(add_watcher::store(&mut ticket, watcher, by.as_ref(), data.system)).await?;
            }
            for file in &data.attachments {
                Box::pin(add_attachment::store(
                    &mut ticket,
                    file.clone(),
                    by.as_ref(),
                    data.system,
                ))
                .await?;
            }
            if let Some(assignee) = assignee {
                activity::record(
                    &ticket,
                    ActivityType::Assigned,
                    by.as_ref(),
                    activity::props([("to", activity::reference(&assignee))]),
                    data.system,
                    None,
                )
                .await?;
                if TicketsConfig::current().auto_watch_assignee.0 {
                    Box::pin(watch::watch(&ticket, &assignee, true)).await?;
                }
                outbox::record(TicketAssigned {
                    ticket: ticket.clone(),
                    assignee,
                    actor: by.clone(),
                })
                .await?;
                // Assigning a new ticket opens it (the `Assigned` automation).
                Box::pin(automation::apply(&ticket, Automation::Assigned, by.as_ref(), None)).await?;
                ticket = Ticket::query().find(ticket.id).await?.unwrap_or(ticket);
            }
            outbox::record(TicketCreated {
                ticket: ticket.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(ticket)
        })
        .await
    }
}

/// The requester as a stored reference: a guest is resolved (errors keyed `guest.<name>`).
pub(crate) async fn requester_ref(requester: &Requester) -> Result<ModelRef, TicketsError> {
    match requester {
        Requester::Guest(guest) => {
            let resolved = super::super::guests::ResolveGuest
                .execute(guest.clone())
                .await
                .map_err(|error| guests::rekey(error, "guest"))?;
            Ok(ModelRef::new(
                <TicketGuest as Model>::META.morph,
                keys::ticket_ref(&resolved.id),
            ))
        }
        Requester::Party(party) => {
            let id = keys::host(&party.id).ok_or_else(|| TicketsError::UnknownAlias {
                kind: "requesters".to_owned(),
                alias: party.kind.clone(),
                key: Some(party.id.to_string()),
            })?;
            Ok(ModelRef::new(party.kind.clone(), keys::host_ref(&id)))
        }
    }
}

async fn apply_assignee_and_due_date(
    ticket: &mut Ticket,
    given: Option<&ModelRef>,
    resolve_due: bool,
    now: laravel::time::Timestamp,
) -> Result<Option<ModelRef>, TicketsError> {
    let assignee = match given {
        Some(given) => Some(Box::pin(parties::assert_assignable(given, ticket)).await?),
        None => match Box::pin(crate::contracts::assignment_strategy())
            .await
            .assignee_for(ticket)
            .await?
        {
            Some(picked) if Box::pin(parties::is_assignable(&picked, ticket)).await => Some(picked),
            _ => None,
        },
    };
    let due_at = if resolve_due {
        Box::pin(crate::contracts::due_date_resolver())
            .await
            .due_at(ticket)
            .await?
    } else {
        None
    };
    if assignee.is_none() && due_at.is_none() {
        return Ok(None);
    }
    let updated_at = ticket.updated_at;
    if let Some(assignee) = &assignee {
        update!(ticket {
            assignee_type: Some(assignee.kind.clone()),
            assignee_id: Some(keys::host_key(assignee)?),
            assigned_at: Some(now),
        })
        .await?;
    }
    if let Some(due_at) = due_at {
        update!(ticket { due_at: Some(due_at) }).await?;
    }
    // The PHP twin saves these without touching `updated_at`.
    if ticket.updated_at != updated_at {
        laravel::db::table(<Ticket as Model>::META.table)
            .filter(laravel::db::col("id").eq(ticket.id))
            .update(laravel::db::Values::new().set("updated_at", updated_at))
            .await?;
        ticket.updated_at = updated_at;
    }
    Ok(assignee)
}
