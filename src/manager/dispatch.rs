//! Runs each operation through its action.

use crate::actions::{
    assignment, attachments, categories, conversation, due, fields, guests, links, merge, tags, tickets, watchers,
};
use crate::error::TicketsError;
use crate::operation::{Operation, Outcome};

/// Runs an operation through its action.
///
/// # Errors
///
/// The action's.
// One arm per operation.
#[allow(clippy::too_many_lines)]
pub(crate) async fn run(operation: Operation) -> Result<Outcome, TicketsError> {
    use Outcome as O;
    Ok(match operation {
        Operation::Create(data) => O::Ticket(Box::pin(tickets::CreateTicket.execute(data)).await?),
        Operation::Update { ticket, data, acting } => {
            O::Ticket(Box::pin(tickets::UpdateTicket.execute(ticket, data, acting.by, acting.system)).await?)
        }
        Operation::ChangePriority {
            ticket,
            priority,
            acting,
        } => O::Ticket(Box::pin(tickets::ChangePriority.execute(ticket, &priority, acting.by, acting.system)).await?),
        Operation::ChangeCategory {
            ticket,
            category,
            acting,
        } => O::Ticket(Box::pin(tickets::ChangeCategory.execute(ticket, category, acting.by, acting.system)).await?),
        Operation::SetDueDate { ticket, due_at, acting } => {
            O::Ticket(Box::pin(tickets::SetDueDate.execute(ticket, due_at, acting.by, acting.system)).await?)
        }
        Operation::ChangeRequester {
            ticket,
            requester,
            acting,
        } => O::Ticket(Box::pin(tickets::ChangeRequester.execute(ticket, requester, acting.by, acting.system)).await?),
        Operation::Delete { ticket, acting } => {
            O::Ticket(Box::pin(tickets::DeleteTicket.execute(ticket, acting.by, acting.system)).await?)
        }
        Operation::Restore { ticket, acting } => {
            O::Ticket(Box::pin(tickets::RestoreTicket.execute(ticket, acting.by, acting.system)).await?)
        }
        Operation::Transition { ticket, data, acting } => O::Transition(Box::new(
            Box::pin(tickets::TransitionTicket.execute(ticket, data, acting.by, acting.system)).await?,
        )),
        Operation::Reply {
            ticket,
            data,
            transition,
            acting,
        } => O::Comment(
            Box::pin(conversation::PostReply.execute(ticket, data, transition, acting.by, acting.system)).await?,
        ),
        Operation::Note { ticket, data, acting } => {
            O::Comment(Box::pin(conversation::PostNote.execute(ticket, data, acting.by, acting.system)).await?)
        }
        Operation::UpdateComment {
            ticket,
            comment,
            body,
            acting,
        } => O::Comment(
            Box::pin(conversation::UpdateComment.execute(ticket, comment, &body, acting.by, acting.system)).await?,
        ),
        Operation::DeleteComment {
            ticket,
            comment,
            acting,
        } => {
            O::Comment(Box::pin(conversation::DeleteComment.execute(ticket, comment, acting.by, acting.system)).await?)
        }
        Operation::Assign {
            ticket,
            assignee,
            acting,
        } => O::Ticket(Box::pin(assignment::AssignTicket.execute(ticket, assignee, acting.by, acting.system)).await?),
        Operation::Unassign { ticket, acting } => {
            O::Ticket(Box::pin(assignment::UnassignTicket.execute(ticket, acting.by, acting.system)).await?)
        }
        Operation::Claim { ticket, acting } => {
            O::Ticket(Box::pin(assignment::ClaimTicket.execute(ticket, acting.by, acting.system)).await?)
        }
        Operation::AddWatcher {
            ticket,
            watcher,
            acting,
        } => O::Ticket(Box::pin(watchers::AddWatcher.execute(ticket, watcher, acting.by, acting.system)).await?),
        Operation::RemoveWatcher {
            ticket,
            watcher,
            acting,
        } => O::Ticket(Box::pin(watchers::RemoveWatcher.execute(ticket, watcher, acting.by, acting.system)).await?),
        Operation::AttachTags { ticket, tags, acting } => {
            O::Ticket(Box::pin(tags::AttachTags.execute(ticket, tags, acting.by, acting.system)).await?)
        }
        Operation::DetachTags { ticket, tags, acting } => {
            O::Ticket(Box::pin(tags::DetachTags.execute(ticket, tags, acting.by, acting.system)).await?)
        }
        Operation::SyncTags { ticket, tags, acting } => {
            O::Ticket(Box::pin(tags::SyncTags.execute(ticket, tags, acting.by, acting.system)).await?)
        }
        Operation::Link {
            ticket,
            related,
            kind,
            acting,
        } => O::Link(Box::pin(links::LinkTickets.execute(ticket, related, kind, acting.by, acting.system)).await?),
        Operation::Unlink {
            ticket,
            related,
            kind,
            acting,
        } => O::Ticket(Box::pin(links::UnlinkTickets.execute(ticket, related, kind, acting.by, acting.system)).await?),
        Operation::Merge {
            source,
            target,
            reason,
            acting,
        } => O::Merge(Box::new(
            Box::pin(merge::MergeTickets.execute(source, target, reason, acting.by, acting.system)).await?,
        )),
        Operation::AddAttachment { ticket, file, acting } => {
            O::Media(Box::pin(attachments::AddAttachment.execute(ticket, file, acting.by, acting.system)).await?)
        }
        Operation::RemoveAttachment { ticket, media, acting } => {
            O::Ticket(Box::pin(attachments::RemoveAttachment.execute(ticket, media, acting.by, acting.system)).await?)
        }
        Operation::SetFields { ticket, values, acting } => {
            O::Ticket(Box::pin(fields::SetFieldValues.execute(ticket, values, acting.by, acting.system)).await?)
        }
        Operation::ForgetFields { ticket, keys, acting } => {
            O::Ticket(Box::pin(fields::ForgetFieldValues.execute(ticket, keys, acting.by, acting.system)).await?)
        }
        Operation::CreateCategory(data) => O::Category(Box::pin(categories::CreateCategory.execute(data)).await?),
        Operation::UpdateCategory { category, data } => {
            O::Category(Box::pin(categories::UpdateCategory.execute(category, data)).await?)
        }
        Operation::MoveCategory {
            category,
            parent,
            position,
        } => O::Category(Box::pin(categories::MoveCategory.execute(category, parent, position)).await?),
        Operation::DeleteCategory {
            category,
            reassign_to,
            by,
        } => O::Category(Box::pin(categories::DeleteCategory.execute(category, reassign_to, by)).await?),
        Operation::RestoreCategory(category) => {
            O::Category(Box::pin(categories::RestoreCategory.execute(category)).await?)
        }
        Operation::DefineField(data) => O::Field(Box::pin(fields::DefineField.execute(data)).await?),
        Operation::UpdateField { field, data } => O::Field(Box::pin(fields::UpdateField.execute(field, data)).await?),
        Operation::DeleteField(field) => O::Field(Box::pin(fields::DeleteField.execute(field)).await?),
        Operation::RestoreField(field) => O::Field(Box::pin(fields::RestoreField.execute(field)).await?),
        Operation::PruneFields { dry_run, chunk } => {
            O::Count(Box::pin(fields::PruneOrphanFieldValues.execute(dry_run, chunk)).await?)
        }
        Operation::CreateTag { data, or_existing } => O::Tag(if or_existing {
            Box::pin(tags::create_tag::store(data, true)).await?
        } else {
            Box::pin(tags::CreateTag.execute(data)).await?
        }),
        Operation::UpdateTag { tag, data } => O::Tag(Box::pin(tags::UpdateTag.execute(tag, data)).await?),
        Operation::DeleteTag { tag, by } => O::Tag(Box::pin(tags::DeleteTag.execute(tag, by)).await?),
        Operation::ResolveGuest(data) => O::Guest(Box::pin(guests::ResolveGuest.execute(data)).await?),
        Operation::UpdateGuest { guest, data } => O::Guest(Box::pin(guests::UpdateGuest.execute(guest, data)).await?),
        Operation::ConvertGuest { guest, user, by } => {
            O::Count(Box::pin(guests::ConvertGuest.execute(guest, user, by)).await?)
        }
        Operation::IssueGuestLink { ticket, guest } => {
            O::Url(Box::pin(guests::IssueGuestLink.execute(ticket, guest)).await?)
        }
        Operation::RevokeGuestAccess { ticket, acting } => {
            O::Ticket(Box::pin(guests::RevokeGuestAccess.execute(ticket, acting.by, acting.system)).await?)
        }
        Operation::Sweep => O::Sweep(Box::pin(due::SweepDueDates.execute()).await?),
    })
}
