//! Every operation the API performs, as data (the PHP `TicketsManager::perform` seam): the
//! manager builds one, [`TicketsApi::perform`](crate::TicketsApi::perform) runs it, and the
//! fake records it.

use comments_for_rust_laravel::Comment;
use indexmap::IndexMap;
use laravel::time::Timestamp;
use lifecycle_for_rust_laravel::TransitionResult;
use media_library_for_rust_laravel::Media;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::data::{
    CategoryData, CreateTicket, FieldData, GuestData, MergeResult, ReplyData, Requester, SweepResult, TagData,
    TagInput, TransitionData, UpdateCategory, UpdateField, UpdateTag, UpdateTicket,
};
use crate::enums::{LinkType, TicketOperation};
use crate::error::TicketsError;
use crate::models::{Ticket, TicketCategory, TicketField, TicketGuest, TicketLink, TicketTag};

/// Who performs an operation on a ticket.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Acting {
    /// The actor (`None`: the authenticated user, or nobody).
    pub by: Option<ModelRef>,
    /// Whether the system acts.
    pub system: bool,
}

/// One operation, with everything it needs.
#[derive(Debug, Clone)]
#[allow(missing_docs)]
pub enum Operation {
    Create(CreateTicket),
    Update {
        ticket: Ticket,
        data: UpdateTicket,
        acting: Acting,
    },
    ChangePriority {
        ticket: Ticket,
        priority: String,
        acting: Acting,
    },
    ChangeCategory {
        ticket: Ticket,
        category: Option<i64>,
        acting: Acting,
    },
    SetDueDate {
        ticket: Ticket,
        due_at: Option<Timestamp>,
        acting: Acting,
    },
    ChangeRequester {
        ticket: Ticket,
        requester: Requester,
        acting: Acting,
    },
    Delete {
        ticket: Ticket,
        acting: Acting,
    },
    Restore {
        ticket: Ticket,
        acting: Acting,
    },
    Transition {
        ticket: Ticket,
        data: TransitionData,
        acting: Acting,
    },
    Reply {
        ticket: Ticket,
        data: ReplyData,
        transition: Option<TransitionData>,
        acting: Acting,
    },
    Note {
        ticket: Ticket,
        data: ReplyData,
        acting: Acting,
    },
    UpdateComment {
        ticket: Ticket,
        comment: Comment,
        body: String,
        acting: Acting,
    },
    DeleteComment {
        ticket: Ticket,
        comment: Comment,
        acting: Acting,
    },
    Assign {
        ticket: Ticket,
        assignee: ModelRef,
        acting: Acting,
    },
    Unassign {
        ticket: Ticket,
        acting: Acting,
    },
    Claim {
        ticket: Ticket,
        acting: Acting,
    },
    AddWatcher {
        ticket: Ticket,
        watcher: ModelRef,
        acting: Acting,
    },
    RemoveWatcher {
        ticket: Ticket,
        watcher: ModelRef,
        acting: Acting,
    },
    AttachTags {
        ticket: Ticket,
        tags: Vec<TagInput>,
        acting: Acting,
    },
    DetachTags {
        ticket: Ticket,
        tags: Vec<TagInput>,
        acting: Acting,
    },
    SyncTags {
        ticket: Ticket,
        tags: Vec<TagInput>,
        acting: Acting,
    },
    Link {
        ticket: Ticket,
        related: Ticket,
        kind: LinkType,
        acting: Acting,
    },
    Unlink {
        ticket: Ticket,
        related: Ticket,
        kind: LinkType,
        acting: Acting,
    },
    Merge {
        source: Ticket,
        target: Ticket,
        reason: Option<String>,
        acting: Acting,
    },
    AddAttachment {
        ticket: Ticket,
        file: AddMedia,
        acting: Acting,
    },
    RemoveAttachment {
        ticket: Ticket,
        media: String,
        acting: Acting,
    },
    SetFields {
        ticket: Ticket,
        values: IndexMap<String, Value>,
        acting: Acting,
    },
    ForgetFields {
        ticket: Ticket,
        keys: Vec<String>,
        acting: Acting,
    },
    CreateCategory(CategoryData),
    UpdateCategory {
        category: TicketCategory,
        data: UpdateCategory,
    },
    MoveCategory {
        category: TicketCategory,
        parent: Option<i64>,
        position: Option<i64>,
    },
    DeleteCategory {
        category: TicketCategory,
        reassign_to: Option<i64>,
        by: Option<ModelRef>,
    },
    RestoreCategory(TicketCategory),
    DefineField(FieldData),
    UpdateField {
        field: TicketField,
        data: UpdateField,
    },
    DeleteField(TicketField),
    RestoreField(TicketField),
    PruneFields {
        dry_run: bool,
        chunk: u64,
    },
    CreateTag {
        data: TagData,
        or_existing: bool,
    },
    UpdateTag {
        tag: TicketTag,
        data: UpdateTag,
    },
    DeleteTag {
        tag: TicketTag,
        by: Option<ModelRef>,
    },
    ResolveGuest(GuestData),
    UpdateGuest {
        guest: TicketGuest,
        data: GuestData,
    },
    ConvertGuest {
        guest: TicketGuest,
        user: ModelRef,
        by: Option<ModelRef>,
    },
    IssueGuestLink {
        ticket: Ticket,
        guest: Option<ModelRef>,
    },
    RevokeGuestAccess {
        ticket: Ticket,
        acting: Acting,
    },
    Sweep,
}

/// What an operation returned. Its `Debug` output leaves out a [`Url`](Self::Url) (a signed
/// guest link).
#[derive(Clone)]
#[allow(missing_docs)]
pub enum Outcome {
    Ticket(Ticket),
    Transition(Box<TransitionResult>),
    Comment(Comment),
    Link(TicketLink),
    Merge(Box<MergeResult>),
    Media(Media),
    Category(TicketCategory),
    Field(TicketField),
    Tag(TicketTag),
    Guest(TicketGuest),
    Count(u64),
    Url(String),
    Sweep(SweepResult),
}

impl std::fmt::Debug for Outcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ticket(value) => f.debug_tuple("Ticket").field(value).finish(),
            Self::Transition(value) => f.debug_tuple("Transition").field(value).finish(),
            Self::Comment(value) => f.debug_tuple("Comment").field(value).finish(),
            Self::Link(value) => f.debug_tuple("Link").field(value).finish(),
            Self::Merge(value) => f.debug_tuple("Merge").field(value).finish(),
            Self::Media(value) => f.debug_tuple("Media").field(value).finish(),
            Self::Category(value) => f.debug_tuple("Category").field(value).finish(),
            Self::Field(value) => f.debug_tuple("Field").field(value).finish(),
            Self::Tag(value) => f.debug_tuple("Tag").field(value).finish(),
            Self::Guest(value) => f.debug_tuple("Guest").field(value).finish(),
            Self::Count(value) => f.debug_tuple("Count").field(value).finish(),
            Self::Url(_) => f.debug_tuple("Url").field(&"[redacted]").finish(),
            Self::Sweep(value) => f.debug_tuple("Sweep").field(value).finish(),
        }
    }
}

impl Operation {
    /// The kind (the PHP `TicketOperation` case).
    #[must_use]
    pub const fn kind(&self) -> TicketOperation {
        match self {
            Self::Create(_) => TicketOperation::Create,
            Self::Update { .. } => TicketOperation::Update,
            Self::ChangePriority { .. } => TicketOperation::ChangePriority,
            Self::ChangeCategory { .. } => TicketOperation::ChangeCategory,
            Self::SetDueDate { .. } => TicketOperation::SetDueDate,
            Self::ChangeRequester { .. } => TicketOperation::ChangeRequester,
            Self::Delete { .. } => TicketOperation::Delete,
            Self::Restore { .. } => TicketOperation::Restore,
            Self::Transition { .. } => TicketOperation::Transition,
            Self::Reply { .. } => TicketOperation::Reply,
            Self::Note { .. } => TicketOperation::Note,
            Self::UpdateComment { .. } => TicketOperation::UpdateComment,
            Self::DeleteComment { .. } => TicketOperation::DeleteComment,
            Self::Assign { .. } => TicketOperation::Assign,
            Self::Unassign { .. } => TicketOperation::Unassign,
            Self::Claim { .. } => TicketOperation::Claim,
            Self::AddWatcher { .. } => TicketOperation::AddWatcher,
            Self::RemoveWatcher { .. } => TicketOperation::RemoveWatcher,
            Self::AttachTags { .. } => TicketOperation::AttachTags,
            Self::DetachTags { .. } => TicketOperation::DetachTags,
            Self::SyncTags { .. } => TicketOperation::SyncTags,
            Self::Link { .. } => TicketOperation::Link,
            Self::Unlink { .. } => TicketOperation::Unlink,
            Self::Merge { .. } => TicketOperation::Merge,
            Self::AddAttachment { .. } => TicketOperation::AddAttachment,
            Self::RemoveAttachment { .. } => TicketOperation::RemoveAttachment,
            Self::SetFields { .. } => TicketOperation::SetFields,
            Self::ForgetFields { .. } => TicketOperation::ForgetFields,
            Self::CreateCategory(_) => TicketOperation::CreateCategory,
            Self::UpdateCategory { .. } => TicketOperation::UpdateCategory,
            Self::MoveCategory { .. } => TicketOperation::MoveCategory,
            Self::DeleteCategory { .. } => TicketOperation::DeleteCategory,
            Self::RestoreCategory(_) => TicketOperation::RestoreCategory,
            Self::DefineField(_) => TicketOperation::DefineField,
            Self::UpdateField { .. } => TicketOperation::UpdateField,
            Self::DeleteField(_) => TicketOperation::DeleteField,
            Self::RestoreField(_) => TicketOperation::RestoreField,
            Self::PruneFields { .. } => TicketOperation::PruneFields,
            Self::CreateTag { .. } => TicketOperation::CreateTag,
            Self::UpdateTag { .. } => TicketOperation::UpdateTag,
            Self::DeleteTag { .. } => TicketOperation::DeleteTag,
            Self::ResolveGuest(_) => TicketOperation::ResolveGuest,
            Self::UpdateGuest { .. } => TicketOperation::UpdateGuest,
            Self::ConvertGuest { .. } => TicketOperation::ConvertGuest,
            Self::IssueGuestLink { .. } => TicketOperation::IssueGuestLink,
            Self::RevokeGuestAccess { .. } => TicketOperation::RevokeGuestAccess,
            Self::Sweep => TicketOperation::Sweep,
        }
    }

    /// The ticket the operation runs on (for a merge, the source).
    #[must_use]
    pub const fn ticket(&self) -> Option<&Ticket> {
        match self {
            Self::Update { ticket, .. }
            | Self::ChangePriority { ticket, .. }
            | Self::ChangeCategory { ticket, .. }
            | Self::SetDueDate { ticket, .. }
            | Self::ChangeRequester { ticket, .. }
            | Self::Delete { ticket, .. }
            | Self::Restore { ticket, .. }
            | Self::Transition { ticket, .. }
            | Self::Reply { ticket, .. }
            | Self::Note { ticket, .. }
            | Self::UpdateComment { ticket, .. }
            | Self::DeleteComment { ticket, .. }
            | Self::Assign { ticket, .. }
            | Self::Unassign { ticket, .. }
            | Self::Claim { ticket, .. }
            | Self::AddWatcher { ticket, .. }
            | Self::RemoveWatcher { ticket, .. }
            | Self::AttachTags { ticket, .. }
            | Self::DetachTags { ticket, .. }
            | Self::SyncTags { ticket, .. }
            | Self::Link { ticket, .. }
            | Self::Unlink { ticket, .. }
            | Self::AddAttachment { ticket, .. }
            | Self::RemoveAttachment { ticket, .. }
            | Self::SetFields { ticket, .. }
            | Self::ForgetFields { ticket, .. }
            | Self::IssueGuestLink { ticket, .. }
            | Self::RevokeGuestAccess { ticket, .. }
            | Self::Merge { source: ticket, .. } => Some(ticket),
            _ => None,
        }
    }
}

macro_rules! unwrap_outcome {
    ($($name:ident => $variant:ident($ty:ty)),* $(,)?) => {
        impl Outcome {
            $(
                pub(crate) fn $name(self) -> Result<$ty, TicketsError> {
                    match self {
                        Self::$variant(value) => Ok(value.into()),
                        other => Err(TicketsError::Framework(laravel::Error::msg(format!(
                            "The tickets operation returned {other:?}, not {}.",
                            stringify!($variant)
                        )))),
                    }
                }
            )*
        }
    };
}

unwrap_outcome! {
    into_ticket => Ticket(Ticket),
    into_comment => Comment(Comment),
    into_link => Link(TicketLink),
    into_media => Media(Media),
    into_category => Category(TicketCategory),
    into_field => Field(TicketField),
    into_tag => Tag(TicketTag),
    into_guest => Guest(TicketGuest),
    into_count => Count(u64),
    into_url => Url(String),
    into_sweep => Sweep(SweepResult),
}

impl Outcome {
    pub(crate) fn into_transition(self) -> Result<TransitionResult, TicketsError> {
        match self {
            Self::Transition(result) => Ok(*result),
            other => Err(TicketsError::Framework(laravel::Error::msg(format!(
                "The tickets operation returned {other:?}, not Transition."
            )))),
        }
    }

    pub(crate) fn into_merge(self) -> Result<MergeResult, TicketsError> {
        match self {
            Self::Merge(result) => Ok(*result),
            other => Err(TicketsError::Framework(laravel::Error::msg(format!(
                "The tickets operation returned {other:?}, not Merge."
            )))),
        }
    }

    /// The ticket the outcome is (a created ticket, a merge's source).
    #[must_use]
    pub const fn ticket(&self) -> Option<&Ticket> {
        match self {
            Self::Ticket(ticket) => Some(ticket),
            Self::Merge(result) => Some(&result.source),
            _ => None,
        }
    }
}
