//! Edits a message of a ticket.

use comments_for_rust_laravel::Comment;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketCommentUpdated;
use crate::models::Ticket;
use crate::support::{activity, actor, comments, locks, outbox};

/// Edits a reply or note (the PHP `UpdateCommentAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UpdateComment;

impl UpdateComment {
    /// Edits the message.
    ///
    /// # Errors
    ///
    /// [`TicketsError::CommentNotFound`] for a message of another ticket,
    /// [`TicketsError::Closed`] for a closed ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        comment: Comment,
        body: &str,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Comment, TicketsError> {
        let by = actor::resolve(by, system);
        let body = body.to_owned();
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let comment = comments::assert_on(comment.clone(), &ticket)?;
            comments::assert_open(&ticket)?;
            let updated = comments_for_rust_laravel::comments()
                .await?
                .update(&comment, &body, by.clone())
                .await?;
            // Judged after the edit: an edit the host's moderation now holds is agent-only.
            activity::record(
                &ticket,
                ActivityType::CommentEdited,
                by.as_ref(),
                comments::trail(&updated),
                system,
                Some(comments::visibility(&updated)),
            )
            .await?;
            outbox::record(TicketCommentUpdated {
                ticket: ticket.clone(),
                comment: updated.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(updated)
        })
        .await
    }
}
