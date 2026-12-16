//! Runs each operation through its action.

use std::future::Future;
use std::pin::Pin;

use crate::actions::{
    assignment, attachments, categories, conversation, due, fields, guests, links, merge, tags, tickets, watchers,
};
use crate::error::TicketsError;
use crate::operation::{Operation, Outcome};

/// An operation's run, boxed.
pub(crate) type Running = Pin<Box<dyn Future<Output = Result<Outcome, TicketsError>> + Send>>;

/// Runs an operation through its action. A plain function returning each arm boxed: in a debug
/// build an `async fn` over every action keeps a slot for each action's future in its poll frame,
/// and an at-dispatch listener that runs another ticket action stacks two of those frames (a
/// 2 MiB thread overflowed on PostgreSQL at Laravel Rust 0.3).
///
/// # Errors
///
/// The action's.
// One arm per operation.
#[allow(clippy::too_many_lines)]
pub(crate) fn run(operation: Operation) -> Running {
    use Outcome as O;
    match operation {
        Operation::Create(data) => {
            Box::pin(async move { Ok(O::Ticket(Box::pin(tickets::CreateTicket.execute(data)).await?)) })
        }
        Operation::Update { ticket, data, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::UpdateTicket.execute(ticket, data, acting.by, acting.system)).await?,
            ))
        }),
        Operation::ChangePriority {
            ticket,
            priority,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::ChangePriority.execute(ticket, &priority, acting.by, acting.system)).await?,
            ))
        }),
        Operation::ChangeCategory {
            ticket,
            category,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::ChangeCategory.execute(ticket, category, acting.by, acting.system)).await?,
            ))
        }),
        Operation::SetDueDate { ticket, due_at, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::SetDueDate.execute(ticket, due_at, acting.by, acting.system)).await?,
            ))
        }),
        Operation::ChangeRequester {
            ticket,
            requester,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::ChangeRequester.execute(ticket, requester, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Delete { ticket, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::DeleteTicket.execute(ticket, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Restore { ticket, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tickets::RestoreTicket.execute(ticket, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Transition { ticket, data, acting } => Box::pin(async move {
            Ok(O::Transition(Box::new(
                Box::pin(tickets::TransitionTicket.execute(ticket, data, acting.by, acting.system)).await?,
            )))
        }),
        Operation::Reply {
            ticket,
            data,
            transition,
            acting,
        } => Box::pin(async move {
            Ok(O::Comment(
                Box::pin(conversation::PostReply.execute(ticket, data, transition, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Note { ticket, data, acting } => Box::pin(async move {
            Ok(O::Comment(
                Box::pin(conversation::PostNote.execute(ticket, data, acting.by, acting.system)).await?,
            ))
        }),
        Operation::UpdateComment {
            ticket,
            comment,
            body,
            acting,
        } => Box::pin(async move {
            Ok(O::Comment(
                Box::pin(conversation::UpdateComment.execute(ticket, comment, &body, acting.by, acting.system)).await?,
            ))
        }),
        Operation::DeleteComment {
            ticket,
            comment,
            acting,
        } => Box::pin(async move {
            Ok(O::Comment(
                Box::pin(conversation::DeleteComment.execute(ticket, comment, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Assign {
            ticket,
            assignee,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(assignment::AssignTicket.execute(ticket, assignee, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Unassign { ticket, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(assignment::UnassignTicket.execute(ticket, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Claim { ticket, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(assignment::ClaimTicket.execute(ticket, acting.by, acting.system)).await?,
            ))
        }),
        Operation::AddWatcher {
            ticket,
            watcher,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(watchers::AddWatcher.execute(ticket, watcher, acting.by, acting.system)).await?,
            ))
        }),
        Operation::RemoveWatcher {
            ticket,
            watcher,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(watchers::RemoveWatcher.execute(ticket, watcher, acting.by, acting.system)).await?,
            ))
        }),
        Operation::AttachTags { ticket, tags, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tags::AttachTags.execute(ticket, tags, acting.by, acting.system)).await?,
            ))
        }),
        Operation::DetachTags { ticket, tags, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tags::DetachTags.execute(ticket, tags, acting.by, acting.system)).await?,
            ))
        }),
        Operation::SyncTags { ticket, tags, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(tags::SyncTags.execute(ticket, tags, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Link {
            ticket,
            related,
            kind,
            acting,
        } => Box::pin(async move {
            Ok(O::Link(
                Box::pin(links::LinkTickets.execute(ticket, related, kind, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Unlink {
            ticket,
            related,
            kind,
            acting,
        } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(links::UnlinkTickets.execute(ticket, related, kind, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Merge {
            source,
            target,
            reason,
            acting,
        } => Box::pin(async move {
            Ok(O::Merge(Box::new(
                Box::pin(merge::MergeTickets.execute(source, target, reason, acting.by, acting.system)).await?,
            )))
        }),
        Operation::AddAttachment { ticket, file, acting } => Box::pin(async move {
            Ok(O::Media(
                Box::pin(attachments::AddAttachment.execute(ticket, file, acting.by, acting.system)).await?,
            ))
        }),
        Operation::RemoveAttachment { ticket, media, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(attachments::RemoveAttachment.execute(ticket, media, acting.by, acting.system)).await?,
            ))
        }),
        Operation::SetFields { ticket, values, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(fields::SetFieldValues.execute(ticket, values, acting.by, acting.system)).await?,
            ))
        }),
        Operation::ForgetFields { ticket, keys, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(fields::ForgetFieldValues.execute(ticket, keys, acting.by, acting.system)).await?,
            ))
        }),
        Operation::CreateCategory(data) => {
            Box::pin(async move { Ok(O::Category(Box::pin(categories::CreateCategory.execute(data)).await?)) })
        }
        Operation::UpdateCategory { category, data } => Box::pin(async move {
            Ok(O::Category(
                Box::pin(categories::UpdateCategory.execute(category, data)).await?,
            ))
        }),
        Operation::MoveCategory {
            category,
            parent,
            position,
        } => Box::pin(async move {
            Ok(O::Category(
                Box::pin(categories::MoveCategory.execute(category, parent, position)).await?,
            ))
        }),
        Operation::DeleteCategory {
            category,
            reassign_to,
            by,
        } => Box::pin(async move {
            Ok(O::Category(
                Box::pin(categories::DeleteCategory.execute(category, reassign_to, by)).await?,
            ))
        }),
        Operation::RestoreCategory(category) => Box::pin(async move {
            Ok(O::Category(
                Box::pin(categories::RestoreCategory.execute(category)).await?,
            ))
        }),
        Operation::DefineField(data) => {
            Box::pin(async move { Ok(O::Field(Box::pin(fields::DefineField.execute(data)).await?)) })
        }
        Operation::UpdateField { field, data } => {
            Box::pin(async move { Ok(O::Field(Box::pin(fields::UpdateField.execute(field, data)).await?)) })
        }
        Operation::DeleteField(field) => {
            Box::pin(async move { Ok(O::Field(Box::pin(fields::DeleteField.execute(field)).await?)) })
        }
        Operation::RestoreField(field) => {
            Box::pin(async move { Ok(O::Field(Box::pin(fields::RestoreField.execute(field)).await?)) })
        }
        Operation::PruneFields { dry_run, chunk } => Box::pin(async move {
            Ok(O::Count(
                Box::pin(fields::PruneOrphanFieldValues.execute(dry_run, chunk)).await?,
            ))
        }),
        Operation::CreateTag { data, or_existing } => Box::pin(async move {
            Ok(O::Tag(if or_existing {
                Box::pin(tags::create_tag::store(data, true)).await?
            } else {
                Box::pin(tags::CreateTag.execute(data)).await?
            }))
        }),
        Operation::UpdateTag { tag, data } => {
            Box::pin(async move { Ok(O::Tag(Box::pin(tags::UpdateTag.execute(tag, data)).await?)) })
        }
        Operation::DeleteTag { tag, by } => {
            Box::pin(async move { Ok(O::Tag(Box::pin(tags::DeleteTag.execute(tag, by)).await?)) })
        }
        Operation::ResolveGuest(data) => {
            Box::pin(async move { Ok(O::Guest(Box::pin(guests::ResolveGuest.execute(data)).await?)) })
        }
        Operation::UpdateGuest { guest, data } => {
            Box::pin(async move { Ok(O::Guest(Box::pin(guests::UpdateGuest.execute(guest, data)).await?)) })
        }
        Operation::ConvertGuest { guest, user, by } => {
            Box::pin(async move { Ok(O::Count(Box::pin(guests::ConvertGuest.execute(guest, user, by)).await?)) })
        }
        Operation::IssueGuestLink { ticket, guest } => {
            Box::pin(async move { Ok(O::Url(Box::pin(guests::IssueGuestLink.execute(ticket, guest)).await?)) })
        }
        Operation::RevokeGuestAccess { ticket, acting } => Box::pin(async move {
            Ok(O::Ticket(
                Box::pin(guests::RevokeGuestAccess.execute(ticket, acting.by, acting.system)).await?,
            ))
        }),
        Operation::Sweep => Box::pin(async move { Ok(O::Sweep(Box::pin(due::SweepDueDates.execute()).await?)) }),
    }
}
