//! Merges a ticket into another.

use comments_for_rust_laravel::Comment;
use indexmap::IndexMap;
use laravel::model::{create, update};
use media_library_for_rust_laravel::data::MediaTarget;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, json};

use crate::config::TicketsConfig;
use crate::data::{MergeResult, ReplyData};
use crate::enums::{ActivityType, ActivityVisibility, AuthorRole, Automation, LinkType, StatusCategory};
use crate::error::{TicketsError, message};
use crate::events::TicketMerged;
use crate::models::{Ticket, TicketLink, TicketWatcher};
use crate::parties::int_key;
use crate::support::{
    access, activity, actor, attachments, automation, comments, input, locks, outbox, tagging, tags, visibility, watch,
};

/// Merges a ticket into another (the PHP `MergeTicketsAction`): its messages, watchers, tags
/// and (optionally) attachments move; both tickets get a system message; the source is
/// dismissed and its guest links die.
#[derive(Debug, Clone, Copy, Default)]
pub struct MergeTickets;

fn invalid(key_message: &'static str, reference: &str, last: &str) -> TicketsError {
    TicketsError::InvalidMerge {
        key_message,
        reference: reference.to_owned(),
        last: last.to_owned(),
    }
}

impl MergeTickets {
    /// Merges `source` into `target`.
    ///
    /// # Errors
    ///
    /// [`TicketsError::InvalidMerge`]: the same ticket, a closed or merged one, across projects,
    /// or an actor without the merge ability.
    pub async fn execute(
        &self,
        source: Ticket,
        target: Ticket,
        reason: Option<String>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<MergeResult, TicketsError> {
        let by = actor::resolve(by, system);
        if source.id == target.id {
            return Err(invalid("merge.same", "", ""));
        }
        if let Some(by) = &by
            && !may_merge(by, &source, &target).await
        {
            return Err(invalid("merge.unauthorized", "", ""));
        }
        locks::transaction(async move || {
            let locked = Box::pin(locks::tickets_in_order(&[source.id, target.id])).await?;
            let find = |id: i64| locked.iter().find(|row| row.id == id).cloned();
            let (Some(mut source), Some(mut target)) = (find(source.id), find(target.id)) else {
                return Err(invalid("merge.same", "", ""));
            };
            Box::pin(assert_mergeable(&source, &target)).await?;
            let api = Box::pin(comments_for_rust_laravel::comments()).await?;
            let published = Box::pin(published(&source)).await?;
            let moved = api.transfer(&source.reference_ref(), &target.reference_ref()).await?;
            Box::pin(post_system_messages(&mut source, &mut target)).await?;
            Box::pin(merge_watchers(&source, &target)).await?;
            Box::pin(merge_tags(&source, &mut target, by.as_ref(), system)).await?;
            let moved_attachments = Box::pin(move_attachments(&source, &target)).await?;
            let linked = TicketLink::query()
                .filter(TicketLink::ticket_id.eq(source.id))
                .filter(TicketLink::related_ticket_id.eq(target.id))
                .filter(TicketLink::kind.eq(LinkType::Duplicates))
                .exists()
                .await?;
            if !linked {
                create!(TicketLink {
                    ticket_id: source.id,
                    related_ticket_id: target.id,
                    kind: LinkType::Duplicates,
                    created_by_type: by.as_ref().map(|by| by.kind.clone()),
                    created_by_id: by.as_ref().and_then(|by| int_key(&by.id)),
                    created_at: Some(crate::support::dates::now()),
                })
                .await?;
            }
            update!(source {
                merged_into_id: Some(target.id)
            })
            .await?;
            // Every guest link to the source dies with it (`GuestAccessRevoked`).
            let by_ref = by.clone();
            source = locks::transaction(async move || {
                let mut locked = Box::pin(locks::ticket(source.id, false)).await?;
                Box::pin(access::bump(&mut locked, by_ref.as_ref(), system)).await?;
                Ok(locked)
            })
            .await?;
            let reason_text = format!("merged:{}", target.reference);
            Box::pin(automation::apply(
                &source,
                Automation::Merged,
                by.as_ref(),
                Some(&reason_text),
            ))
            .await?;
            source = Box::pin(locks::ticket(source.id, true)).await?;
            Box::pin(record_merge(
                &source,
                &target,
                published,
                moved,
                moved_attachments,
                reason.as_deref(),
                by.as_ref(),
                system,
            ))
            .await?;
            let result = MergeResult {
                source: source.clone(),
                target: target.clone(),
                comments: moved,
                attachments: moved_attachments,
            };
            outbox::record(TicketMerged {
                source: source.clone(),
                target: target.clone(),
                result: result.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(result)
        })
        .await
    }
}

async fn may_merge(by: &ModelRef, source: &Ticket, target: &Ticket) -> bool {
    let ability = TicketsConfig::current().ability_merge;
    Box::pin(crate::authorization::allows(&ability, Some(by))).await
        && Box::pin(visibility::is_agent_for(Some(by), source)).await
        && Box::pin(visibility::is_agent_for(Some(by), target)).await
}

async fn assert_mergeable(source: &Ticket, target: &Ticket) -> Result<(), TicketsError> {
    if source.merged_into_id.is_some() {
        return Err(invalid("merge.source_merged", &source.reference, ""));
    }
    if source.status_category() == Some(StatusCategory::Closed) {
        return Err(invalid("merge.source_closed", &source.reference, ""));
    }
    if target.merged_into_id.is_some() {
        let last = Box::pin(final_target(target)).await?;
        return Err(invalid("merge.target_merged", &target.reference, &last.reference));
    }
    if target.status_category() == Some(StatusCategory::Closed) {
        return Err(invalid("merge.target_closed", &target.reference, ""));
    }
    if !TicketsConfig::current().merge_cross_project.0
        && (source.project_type != target.project_type || source.project_id != target.project_id)
    {
        return Err(invalid("merge.cross_project", "", ""));
    }
    Ok(())
}

async fn final_target(ticket: &Ticket) -> Result<Ticket, TicketsError> {
    let mut ticket = ticket.clone();
    let mut seen = Vec::new();
    while let Some(next_id) = ticket.merged_into_id {
        if seen.len() >= 100 {
            break;
        }
        seen.push(ticket.id);
        let Some(next) = Ticket::query().find(next_id).await? else {
            break;
        };
        if seen.contains(&next.id) {
            break;
        }
        ticket = next;
    }
    Ok(ticket)
}

/// How many of the source's messages are public.
async fn published(source: &Ticket) -> Result<u64, TicketsError> {
    let all: Vec<Comment> = comments_for_rust_laravel::for_subject(&source.reference_ref())
        .builder()?
        .get()
        .await?;
    Ok(all.iter().filter(|comment| comments::is_published(comment)).count() as u64)
}

async fn post_system_messages(source: &mut Ticket, target: &mut Ticket) -> Result<(), TicketsError> {
    let channel = input::channel(None)?;
    let note = ReplyData::new(message("merge.note_on_target", &[("source", &source.reference)]));
    Box::pin(comments::write(target, None, AuthorRole::System, &note, &channel, true)).await?;
    let reply = ReplyData::new(message("merge.reply_on_source", &[("target", &target.reference)]));
    Box::pin(comments::write(
        source,
        None,
        AuthorRole::System,
        &reply,
        &channel,
        false,
    ))
    .await?;
    Ok(())
}

async fn merge_watchers(source: &Ticket, target: &Ticket) -> Result<(), TicketsError> {
    let watches = TicketWatcher::query()
        .filter(TicketWatcher::ticket_id.eq(source.id))
        .order_by(TicketWatcher::id.asc())
        .get()
        .await?;
    for watched in watches {
        Box::pin(watch::watch(
            target,
            &ModelRef::new(watched.watcher_type.clone(), watched.watcher_id),
            watched.auto,
        ))
        .await?;
    }
    if source.requester_type != target.requester_type || source.requester_id != target.requester_id {
        Box::pin(watch::watch(target, &source.requester(), true)).await?;
    }
    Ok(())
}

async fn merge_tags(
    source: &Ticket,
    target: &mut Ticket,
    by: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    let add: IndexMap<i64, _> = tagging::of(source.id)
        .await?
        .into_iter()
        .filter(|tag| tags::fits(tag, tagging::scope(target)))
        .map(|tag| (tag.id, tag))
        .collect();
    Box::pin(tagging::change(target, add, IndexMap::new(), by, system)).await
}

async fn move_attachments(source: &Ticket, target: &Ticket) -> Result<u64, TicketsError> {
    if !TicketsConfig::current().merge_move_attachments.0 {
        return Ok(0);
    }
    let bucket = TicketsConfig::current().bucket()?;
    let media = Box::pin(media_library_for_rust_laravel::media_library()).await?;
    let mut moved = 0;
    for file in Box::pin(attachments::all(source)).await? {
        media
            .move_to(&file, MediaTarget::owner(target.reference_ref()).bucket(bucket.clone()))
            .await?;
        moved += 1;
    }
    Ok(moved)
}

#[allow(clippy::too_many_arguments)]
async fn record_merge(
    source: &Ticket,
    target: &Ticket,
    published: u64,
    moved: u64,
    moved_attachments: u64,
    reason: Option<&str>,
    by: Option<&ModelRef>,
    system: bool,
) -> Result<(), TicketsError> {
    activity::record(
        source,
        ActivityType::Merged,
        by,
        activity::props([
            ("into", json!(target.reference)),
            ("comments", json!(published)),
            ("attachments", json!(moved_attachments)),
        ]),
        system,
        None,
    )
    .await?;
    activity::record(
        target,
        ActivityType::MergedFrom,
        by,
        activity::props([("from", json!(source.reference)), ("comments", json!(published))]),
        system,
        None,
    )
    .await?;
    if published == moved && reason.is_none() {
        return Ok(());
    }
    let mut extra = Map::new();
    extra.insert("comments".to_owned(), json!(moved));
    if let Some(reason) = reason {
        extra.insert("reason".to_owned(), json!(reason));
    }
    let mut on_source = Map::new();
    on_source.insert("into".to_owned(), json!(target.reference));
    on_source.extend(extra.clone());
    on_source.insert("attachments".to_owned(), json!(moved_attachments));
    Box::pin(activity::record(
        source,
        ActivityType::Merged,
        by,
        on_source,
        system,
        Some(ActivityVisibility::Internal),
    ))
    .await?;
    let mut on_target = Map::new();
    on_target.insert("from".to_owned(), json!(source.reference));
    on_target.extend(extra);
    Box::pin(activity::record(
        target,
        ActivityType::MergedFrom,
        by,
        on_target,
        system,
        Some(ActivityVisibility::Internal),
    ))
    .await?;
    Ok(())
}
