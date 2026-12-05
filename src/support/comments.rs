//! Tickets on top of comments (the PHP `TicketComments`): the `tickets` meta key of a reply or
//! note, internal notes, author roles and the published-message filter.

use comments_for_rust_laravel::{Comment, CommentStatus, Meta};
use laravel::db::{self, Builder};
use laravel::model::Model;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value, json};

use crate::enums::{ActivityVisibility, AuthorRole};
use crate::error::TicketsError;
use crate::models::Ticket;

/// The comment meta key tickets writes under.
pub(crate) const META: &str = "tickets";

/// The meta of a reply or note: the host's keys plus `tickets: {internal, role, channel}`.
pub(crate) fn meta(host: &Map<String, Value>, internal: bool, role: AuthorRole, channel: &str) -> Meta {
    let mut map = host.clone();
    map.insert(
        META.to_owned(),
        json!({"internal": internal, "role": role.as_str(), "channel": channel}),
    );
    Meta(map)
}

/// Whether the comment is an internal note (hidden, or flagged internal).
pub(crate) fn is_internal(comment: &Comment) -> bool {
    !comment.visible || comment.meta_value("tickets.internal") == Some(&Value::Bool(true))
}

/// The author role a message was written in.
pub(crate) fn role(comment: &Comment) -> Option<AuthorRole> {
    comment
        .meta_value("tickets.role")
        .and_then(Value::as_str)
        .and_then(AuthorRole::parse)
}

/// Who sees the activity entry of a message.
pub(crate) fn visibility(comment: &Comment) -> ActivityVisibility {
    if !is_internal(comment) && comment.status == CommentStatus::Approved {
        ActivityVisibility::Public
    } else {
        ActivityVisibility::Internal
    }
}

/// Whether the message is public: visible, approved, not internal.
pub(crate) fn is_published(comment: &Comment) -> bool {
    comment.visible && comment.status == CommentStatus::Approved && !is_internal(comment)
}

/// `comments` narrowed to the published ones, as [`is_published`] reads a row (the PHP
/// `TicketComments::wherePublished`).
pub(crate) fn published(comments: Builder<Comment>) -> Builder<Comment> {
    comments
        .filter(Comment::visible.eq(true))
        .filter(Comment::status.eq(CommentStatus::Approved))
        .filter(!db::col("comments.meta->tickets->internal").json_contains(true))
}

/// The activity trail of a message: `{comment, role}`.
pub(crate) fn trail(comment: &Comment) -> Map<String, Value> {
    let mut trail = Map::new();
    trail.insert("comment".to_owned(), json!(comment.id));
    if let Some(role) = role(comment) {
        trail.insert("role".to_owned(), json!(role.as_str()));
    }
    trail
}

/// Whether the comment belongs to the ticket.
pub(crate) fn belongs_to(comment: &Comment, ticket: &Ticket) -> bool {
    comment.commentable_type == <Ticket as Model>::META.morph && comment.commentable_id == ticket.id
}

/// The comment, once it is known to belong to the ticket.
pub(crate) fn assert_on(comment: Comment, ticket: &Ticket) -> Result<Comment, TicketsError> {
    if belongs_to(&comment, ticket) {
        Ok(comment)
    } else {
        Err(TicketsError::CommentNotFound {
            comment: comment.id.to_string(),
            reference: ticket.reference.clone(),
        })
    }
}

/// Writes a reply or note (the PHP `WriteTicketCommentAction`): the comment with the
/// `tickets` meta, auto-approved when held and allowed, its files, and the activity clock.
pub(crate) async fn write(
    ticket: &mut Ticket,
    author: Option<&ModelRef>,
    role: AuthorRole,
    data: &crate::data::ReplyData,
    channel: &str,
    internal: bool,
) -> Result<Comment, TicketsError> {
    let mut builder = comments_for_rust_laravel::on(ticket.reference_ref())
        .body(data.body.clone())
        .visible(!internal)
        .meta(meta(&data.meta, internal, role, channel));
    if let Some(author) = author {
        builder = builder.by(author.clone());
    }
    let mut comment = builder.post().await?;
    let api = Box::pin(comments_for_rust_laravel::comments()).await?;
    if comment.status == CommentStatus::Pending
        && crate::config::TicketsConfig::current().comments_auto_approve.0
        && !api.blocklisted(&data.body).await?
    {
        comment = api.approve(&comment).await?;
    }
    if !data.attachments.is_empty() {
        let media = Box::pin(media_library_for_rust_laravel::media_library()).await?;
        let bucket = comments_for_rust_laravel::CommentsConfig::current().attachments_bucket();
        let owner = ModelRef::new(<Comment as Model>::META.morph, comment.id);
        for file in &data.attachments {
            media
                .add(file.clone().to(owner.clone()).to_bucket(bucket.clone()))
                .await?;
        }
    }
    Box::pin(super::access::touch_activity(ticket)).await?;
    Ok(comment)
}

/// The role an author writes in (the PHP `ResolveAuthorRoleAction`).
pub(crate) async fn author_role(ticket: &Ticket, author: Option<&ModelRef>) -> Result<AuthorRole, TicketsError> {
    let Some(author) = author else {
        return Ok(AuthorRole::System);
    };
    if super::visibility::is_requester(author, ticket) {
        return Ok(AuthorRole::Requester);
    }
    if Box::pin(super::visibility::is_agent_for(Some(author), ticket)).await {
        return Ok(AuthorRole::Agent);
    }
    if crate::config::TicketsConfig::current().watchers_can_view.0
        && Box::pin(super::visibility::is_watcher(author, ticket)).await
    {
        return Ok(AuthorRole::Participant);
    }
    Err(TicketsError::AccessDenied {
        key_message: "conversation.not_a_participant",
        reference: ticket.reference.clone(),
    })
}

/// Refuses a message on a closed ticket.
pub(crate) fn assert_open(ticket: &Ticket) -> Result<(), TicketsError> {
    if ticket.status_category() == Some(crate::enums::StatusCategory::Closed) {
        return Err(TicketsError::Closed {
            reference: ticket.reference.clone(),
        });
    }
    Ok(())
}
