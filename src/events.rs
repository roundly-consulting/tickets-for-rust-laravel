//! The package's events (the PHP twin's 34, same names and fields). Every ticket event but
//! `GuestConverted` implements [`TicketEvent`]. They reach listeners after the transaction
//! commits, in the PHP order (see `support::outbox`).

use comments_for_rust_laravel::Comment;
use laravel::event::Event;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::Media;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::data::MergeResult;
use crate::enums::{AuthorRole, LinkType};
use crate::models::{Ticket, TicketGuest, TicketTag};

/// Every ticket event: one type to listen to for an audit log or a feed.
pub trait TicketEvent {
    /// The ticket the event is about (for `TicketMerged`, the source).
    fn ticket(&self) -> &Ticket;

    /// Who acted: `None` for the system, and for the events nobody acts in (`TicketOverdue`,
    /// `TicketDueSoon`, `TicketMentioned`).
    fn actor(&self) -> Option<&ModelRef>;
}

/// The ticket's guest links were revoked: `version` is the new access version.
#[derive(Debug, Clone, Event)]
pub struct GuestAccessRevoked {
    /// The ticket.
    pub ticket: Ticket,
    /// The new access version.
    pub version: i64,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for GuestAccessRevoked {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A guest became a user: their `tickets` tickets moved to `user`.
#[derive(Debug, Clone, Event)]
pub struct GuestConverted {
    /// The guest.
    pub guest: TicketGuest,
    /// The user.
    pub user: ModelRef,
    /// How many tickets moved.
    pub tickets: u64,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

/// A ticket was assigned.
#[derive(Debug, Clone, Event)]
pub struct TicketAssigned {
    /// The ticket.
    pub ticket: Ticket,
    /// The assignee.
    pub assignee: ModelRef,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketAssigned {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A file was attached to a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketAttachmentAdded {
    /// The ticket.
    pub ticket: Ticket,
    /// The file.
    pub media: Media,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketAttachmentAdded {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A file was removed from a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketAttachmentRemoved {
    /// The ticket.
    pub ticket: Ticket,
    /// The file.
    pub media: Media,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketAttachmentRemoved {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket moved to another category.
#[derive(Debug, Clone, Event)]
pub struct TicketCategoryChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The old category.
    pub from: Option<i64>,
    /// The new category.
    pub to: Option<i64>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketCategoryChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket was closed.
#[derive(Debug, Clone, Event)]
pub struct TicketClosed {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketClosed {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A message of a ticket was deleted.
#[derive(Debug, Clone, Event)]
pub struct TicketCommentDeleted {
    /// The ticket.
    pub ticket: Ticket,
    /// The message.
    pub comment: Comment,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketCommentDeleted {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A message of a ticket was edited.
#[derive(Debug, Clone, Event)]
pub struct TicketCommentUpdated {
    /// The ticket.
    pub ticket: Ticket,
    /// The message.
    pub comment: Comment,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketCommentUpdated {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket was filed.
#[derive(Debug, Clone, Event)]
pub struct TicketCreated {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketCreated {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket was trashed.
#[derive(Debug, Clone, Event)]
pub struct TicketDeleted {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketDeleted {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket's due date changed.
#[derive(Debug, Clone, Event)]
pub struct TicketDueDateChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The old due date.
    pub from: Option<Timestamp>,
    /// The new due date.
    pub to: Option<Timestamp>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketDueDateChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// The sweep found a ticket due within the window.
#[derive(Debug, Clone, Event)]
pub struct TicketDueSoon {
    /// The ticket.
    pub ticket: Ticket,
    /// When it is due.
    pub due_at: Timestamp,
}

impl TicketEvent for TicketDueSoon {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        None
    }
}

/// Custom field values of a ticket changed (the keys only, never the values).
#[derive(Debug, Clone, Event)]
pub struct TicketFieldsChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The keys written.
    pub keys: Vec<String>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketFieldsChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// An agent replied to a ticket for the first time.
#[derive(Debug, Clone, Event)]
pub struct TicketFirstResponded {
    /// The ticket.
    pub ticket: Ticket,
    /// The reply.
    pub comment: Comment,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketFirstResponded {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Two tickets were linked.
#[derive(Debug, Clone, Event)]
pub struct TicketLinked {
    /// The ticket the link starts at.
    pub ticket: Ticket,
    /// The ticket it points at.
    pub related: Ticket,
    /// How they relate.
    pub kind: LinkType,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketLinked {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Someone was mentioned in a ticket message.
#[derive(Debug, Clone, Event)]
pub struct TicketMentioned {
    /// The ticket.
    pub ticket: Ticket,
    /// The message.
    pub comment: Comment,
    /// Who was mentioned.
    pub mentioned: ModelRef,
}

impl TicketEvent for TicketMentioned {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        None
    }
}

/// A ticket was merged into another.
#[derive(Debug, Clone, Event)]
pub struct TicketMerged {
    /// The ticket merged away.
    pub source: Ticket,
    /// The ticket it was merged into.
    pub target: Ticket,
    /// What moved.
    pub result: MergeResult,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketMerged {
    fn ticket(&self) -> &Ticket {
        &self.source
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// An internal note was added to a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketNoteAdded {
    /// The ticket.
    pub ticket: Ticket,
    /// The note.
    pub comment: Comment,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketNoteAdded {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// The sweep found a ticket past its due date.
#[derive(Debug, Clone, Event)]
pub struct TicketOverdue {
    /// The ticket.
    pub ticket: Ticket,
    /// When it was due.
    pub due_at: Timestamp,
}

impl TicketEvent for TicketOverdue {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        None
    }
}

/// A ticket's priority changed.
#[derive(Debug, Clone, Event)]
pub struct TicketPriorityChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The old priority.
    pub from: Option<String>,
    /// The new priority.
    pub to: String,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketPriorityChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A resolved ticket was reopened.
#[derive(Debug, Clone, Event)]
pub struct TicketReopened {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketReopened {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A public reply was posted on a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketReplied {
    /// The ticket.
    pub ticket: Ticket,
    /// The reply.
    pub comment: Comment,
    /// Who wrote it.
    pub role: AuthorRole,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketReplied {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket's requester changed.
#[derive(Debug, Clone, Event)]
pub struct TicketRequesterChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The new requester.
    pub requester: ModelRef,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketRequesterChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket was resolved.
#[derive(Debug, Clone, Event)]
pub struct TicketResolved {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketResolved {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A trashed ticket was restored.
#[derive(Debug, Clone, Event)]
pub struct TicketRestored {
    /// The ticket.
    pub ticket: Ticket,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketRestored {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket's status changed.
#[derive(Debug, Clone, Event)]
pub struct TicketStatusChanged {
    /// The ticket.
    pub ticket: Ticket,
    /// The transition.
    pub transition: Option<String>,
    /// The old state.
    pub from: Option<String>,
    /// The new state.
    pub to: String,
    /// Who acted.
    pub actor: Option<ModelRef>,
    /// Whether the system acted.
    pub system: bool,
}

impl TicketEvent for TicketStatusChanged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Tags were attached to a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketTagged {
    /// The ticket.
    pub ticket: Ticket,
    /// The tags.
    pub tags: Vec<TicketTag>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketTagged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket's assignee was removed.
#[derive(Debug, Clone, Event)]
pub struct TicketUnassigned {
    /// The ticket.
    pub ticket: Ticket,
    /// The former assignee.
    pub assignee: Option<ModelRef>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketUnassigned {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A link between two tickets was removed.
#[derive(Debug, Clone, Event)]
pub struct TicketUnlinked {
    /// The ticket the link started at.
    pub ticket: Ticket,
    /// The ticket it pointed at.
    pub related: Ticket,
    /// How they related.
    pub kind: LinkType,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketUnlinked {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Tags were detached from a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketUntagged {
    /// The ticket.
    pub ticket: Ticket,
    /// The tags.
    pub tags: Vec<TicketTag>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketUntagged {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// A ticket's subject, description or meta changed.
#[derive(Debug, Clone, Event)]
pub struct TicketUpdated {
    /// The ticket.
    pub ticket: Ticket,
    /// The columns changed.
    pub changed: Vec<String>,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketUpdated {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Someone started watching a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketWatcherAdded {
    /// The ticket.
    pub ticket: Ticket,
    /// The watcher.
    pub watcher: ModelRef,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketWatcherAdded {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}

/// Someone stopped watching a ticket.
#[derive(Debug, Clone, Event)]
pub struct TicketWatcherRemoved {
    /// The ticket.
    pub ticket: Ticket,
    /// The watcher.
    pub watcher: ModelRef,
    /// Who acted.
    pub actor: Option<ModelRef>,
}

impl TicketEvent for TicketWatcherRemoved {
    fn ticket(&self) -> &Ticket {
        &self.ticket
    }

    fn actor(&self) -> Option<&ModelRef> {
        self.actor.as_ref()
    }
}
