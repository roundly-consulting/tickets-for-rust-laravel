//! Posts a public reply.

use comments_for_rust_laravel::{Comment, CommentStatus};
use laravel::db::{self, Values};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::config::TicketsConfig;
use crate::data::{ReplyData, TransitionData};
use crate::enums::{ActivityType, ActivityVisibility, AuthorRole, Automation, StatusCategory};
use crate::error::TicketsError;
use crate::events::{TicketFirstResponded, TicketReplied};
use crate::models::Ticket;
use crate::support::{activity, actor, automation, comments, input, locks, outbox, watch};

use super::super::tickets::TransitionTicket;

/// Posts a public reply (the PHP `PostReplyAction`): by the requester, an agent, a watching
/// participant or the system; optionally with a transition, else the requester automations;
/// an agent's first reply stamps the first response.
#[derive(Debug, Clone, Copy, Default)]
pub struct PostReply;

impl PostReply {
    /// Posts the reply.
    ///
    /// # Errors
    ///
    /// [`TicketsError::AccessDenied`] for an author who is no participant,
    /// [`TicketsError::Closed`] for a closed ticket, the comments package's refusals.
    pub async fn execute(
        &self,
        ticket: Ticket,
        data: ReplyData,
        transition: Option<TransitionData>,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Comment, TicketsError> {
        let author = actor::resolve(by, system);
        let channel = input::channel(data.channel.as_deref())?;
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let role = Box::pin(comments::author_role(&ticket, author.as_ref())).await?;
            comments::assert_open(&ticket)?;
            let comment = Box::pin(comments::write(
                &mut ticket,
                author.as_ref(),
                role,
                &data,
                &channel,
                false,
            ))
            .await?;
            if role == AuthorRole::Agent
                && let Some(author) = &author
                && TicketsConfig::current().auto_watch_agent_repliers.0
            {
                Box::pin(watch::watch(&ticket, author, true)).await?;
            }
            let published = comment.status == CommentStatus::Approved;
            let mut properties = activity::props([("comment", json!(comment.id)), ("role", json!(role.as_str()))]);
            if !published {
                // A held reply records the transition it asked for and did not get.
                properties.insert("held".to_owned(), json!(true));
                if let Some(transition) = &transition {
                    properties.insert("transition".to_owned(), json!(transition.transition));
                }
            }
            activity::record(
                &ticket,
                ActivityType::Replied,
                author.as_ref(),
                properties,
                system,
                Some(if published {
                    ActivityVisibility::Public
                } else {
                    ActivityVisibility::Internal
                }),
            )
            .await?;
            // A held reply changes nothing but the thread: no transition, no automation.
            if !published {
                return Ok(comment);
            }
            if let Some(transition) = &transition {
                Box::pin(TransitionTicket.execute(ticket.clone(), transition.clone(), author.clone(), system)).await?;
                ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            } else if matches!(role, AuthorRole::Requester | AuthorRole::Participant) {
                let hook = match ticket.status_category() {
                    Some(StatusCategory::Waiting) => Some(Automation::RequesterReplied),
                    Some(StatusCategory::Resolved) if TicketsConfig::current().reply_reopens.0 => {
                        Some(Automation::RequesterReopened)
                    }
                    _ => None,
                };
                if let Some(hook) = hook
                    && Box::pin(automation::apply(&ticket, hook, author.as_ref(), None))
                        .await?
                        .is_some()
                {
                    ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
                }
            }
            if role == AuthorRole::Agent {
                Box::pin(stamp_first_response(&mut ticket, &comment, author.as_ref())).await?;
            }
            outbox::record(TicketReplied {
                ticket: ticket.clone(),
                comment: comment.clone(),
                role,
                actor: author.clone(),
            })
            .await?;
            Ok(comment)
        })
        .await
    }
}

async fn stamp_first_response(
    ticket: &mut Ticket,
    comment: &Comment,
    author: Option<&ModelRef>,
) -> Result<(), TicketsError> {
    let now = crate::support::dates::now();
    let claimed = db::table(<Ticket as Model>::META.table)
        .filter(db::col("id").eq(ticket.id))
        .filter(db::col("first_responded_at").is_null())
        .update(Values::new().set("first_responded_at", now))
        .await?;
    if claimed != 1 {
        return Ok(());
    }
    ticket.first_responded_at = Some(now);
    outbox::record(TicketFirstResponded {
        ticket: ticket.clone(),
        comment: comment.clone(),
        actor: author.cloned(),
    })
    .await?;
    Ok(())
}
