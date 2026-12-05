//! Posts an internal note.

use comments_for_rust_laravel::{Comment, CommentStatus};
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::json;

use crate::config::TicketsConfig;
use crate::data::ReplyData;
use crate::enums::{ActivityType, AuthorRole};
use crate::error::TicketsError;
use crate::events::TicketNoteAdded;
use crate::models::Ticket;
use crate::support::{activity, actor, comments, input, locks, outbox, visibility, watch};

/// Posts an internal note, agents (or the system) only (the PHP `PostNoteAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PostNote;

impl PostNote {
    /// Posts the note.
    ///
    /// # Errors
    ///
    /// [`TicketsError::AccessDenied`] for an author who is no agent of the ticket,
    /// [`TicketsError::Closed`] for a closed ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        data: ReplyData,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Comment, TicketsError> {
        let author = actor::resolve(by, system);
        let channel = input::channel(data.channel.as_deref())?;
        locks::transaction(async move || {
            let mut ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let role = match &author {
                None => AuthorRole::System,
                Some(author) if Box::pin(visibility::is_agent_for(Some(author), &ticket)).await => AuthorRole::Agent,
                Some(_) => {
                    return Err(TicketsError::AccessDenied {
                        key_message: "conversation.not_an_agent",
                        reference: ticket.reference.clone(),
                    });
                }
            };
            comments::assert_open(&ticket)?;
            let comment = Box::pin(comments::write(
                &mut ticket,
                author.as_ref(),
                role,
                &data,
                &channel,
                true,
            ))
            .await?;
            if role == AuthorRole::Agent
                && let Some(author) = &author
                && TicketsConfig::current().auto_watch_agent_repliers.0
            {
                Box::pin(watch::watch(&ticket, author, true)).await?;
            }
            let published = comment.status == CommentStatus::Approved;
            let mut properties = activity::props([("comment", json!(comment.id))]);
            if !published {
                properties.insert("held".to_owned(), json!(true));
            }
            Box::pin(activity::record(
                &ticket,
                ActivityType::NoteAdded,
                author.as_ref(),
                properties,
                system,
                None,
            ))
            .await?;
            if published {
                outbox::record(TicketNoteAdded {
                    ticket: ticket.clone(),
                    comment: comment.clone(),
                    actor: author.clone(),
                })
                .await?;
            }
            Ok(comment)
        })
        .await
    }
}
