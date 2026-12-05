//! Deletes a message of a ticket.

use comments_for_rust_laravel::Comment;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::ActivityType;
use crate::error::TicketsError;
use crate::events::TicketCommentDeleted;
use crate::models::Ticket;
use crate::support::{activity, actor, comments, locks, outbox};

/// Deletes a reply or note (the PHP `DeleteCommentAction`).
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteComment;

impl DeleteComment {
    /// Deletes the message.
    ///
    /// # Errors
    ///
    /// [`TicketsError::CommentNotFound`] for a message of another ticket,
    /// [`TicketsError::Closed`] for a closed ticket.
    pub async fn execute(
        &self,
        ticket: Ticket,
        comment: Comment,
        by: Option<ModelRef>,
        system: bool,
    ) -> Result<Comment, TicketsError> {
        let by = actor::resolve(by, system);
        locks::transaction(async move || {
            let ticket = Box::pin(locks::ticket(ticket.id, false)).await?;
            let comment = comments::assert_on(comment.clone(), &ticket)?;
            comments::assert_open(&ticket)?;
            // Judged before the delete: a requester saw the message only if it was public.
            let visibility = comments::visibility(&comment);
            let deleted = Box::pin(comments_for_rust_laravel::comments())
                .await?
                .delete(&comment)
                .await?;
            activity::record(
                &ticket,
                ActivityType::CommentDeleted,
                by.as_ref(),
                comments::trail(&comment),
                system,
                Some(visibility),
            )
            .await?;
            outbox::record(TicketCommentDeleted {
                ticket: ticket.clone(),
                comment: deleted.clone(),
                actor: by.clone(),
            })
            .await?;
            Ok(deleted)
        })
        .await
    }
}
