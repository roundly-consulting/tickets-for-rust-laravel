//! The package's closed sets, with the PHP twin's stored values, labels (`tickets::enums.*`) and
//! colours.

use enums_for_rust_laravel::Helpers;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

macro_rules! stored {
    ($enum:ident { $($variant:ident => $value:literal),* $(,)? }) => {
        impl $enum {
            /// The stored value.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $value,)*
                }
            }

            /// The case stored as `value`.
            #[must_use]
            pub fn parse(value: &str) -> Option<Self> {
                match value {
                    $($value => Some(Self::$variant),)*
                    _ => None,
                }
            }

            /// Every case, in declaration order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];
        }

        impl std::fmt::Display for $enum {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(self.as_str())
            }
        }
    };
}

/// What happened on a ticket's activity timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.activity_type")]
#[allow(missing_docs)]
pub enum ActivityType {
    #[helpers(color = "green")]
    Created,
    #[helpers(color = "gray")]
    Updated,
    #[helpers(color = "purple")]
    StatusChanged,
    #[helpers(color = "gray")]
    PriorityChanged,
    #[helpers(color = "gray")]
    CategoryChanged,
    #[helpers(color = "blue")]
    Assigned,
    #[helpers(color = "blue")]
    Unassigned,
    #[helpers(color = "gray")]
    DueChanged,
    #[helpers(color = "gray")]
    FieldsChanged,
    #[helpers(color = "gray")]
    Tagged,
    #[helpers(color = "gray")]
    Untagged,
    #[helpers(color = "gray")]
    Linked,
    #[helpers(color = "gray")]
    Unlinked,
    #[helpers(color = "purple")]
    Merged,
    #[helpers(color = "purple")]
    MergedFrom,
    #[helpers(color = "gray")]
    WatcherAdded,
    #[helpers(color = "gray")]
    WatcherRemoved,
    #[helpers(color = "gray")]
    AttachmentAdded,
    #[helpers(color = "gray")]
    AttachmentRemoved,
    #[helpers(color = "gray")]
    Replied,
    #[helpers(color = "amber")]
    NoteAdded,
    #[helpers(color = "gray")]
    CommentEdited,
    #[helpers(color = "gray")]
    CommentDeleted,
    #[helpers(color = "blue")]
    RequesterChanged,
    #[helpers(color = "amber")]
    GuestAccessRevoked,
    #[helpers(color = "red")]
    Overdue,
    #[helpers(color = "red")]
    Deleted,
    #[helpers(color = "green")]
    Restored,
}

stored!(ActivityType {
    Created => "created", Updated => "updated", StatusChanged => "status_changed",
    PriorityChanged => "priority_changed", CategoryChanged => "category_changed", Assigned => "assigned",
    Unassigned => "unassigned", DueChanged => "due_changed", FieldsChanged => "fields_changed",
    Tagged => "tagged", Untagged => "untagged", Linked => "linked", Unlinked => "unlinked",
    Merged => "merged", MergedFrom => "merged_from", WatcherAdded => "watcher_added",
    WatcherRemoved => "watcher_removed", AttachmentAdded => "attachment_added",
    AttachmentRemoved => "attachment_removed", Replied => "replied", NoteAdded => "note_added",
    CommentEdited => "comment_edited", CommentDeleted => "comment_deleted",
    RequesterChanged => "requester_changed", GuestAccessRevoked => "guest_access_revoked",
    Overdue => "overdue", Deleted => "deleted", Restored => "restored",
});

impl ActivityType {
    /// Who sees an entry of this type by default.
    #[must_use]
    pub const fn default_visibility(self) -> ActivityVisibility {
        match self {
            Self::NoteAdded
            | Self::WatcherAdded
            | Self::WatcherRemoved
            | Self::GuestAccessRevoked
            | Self::FieldsChanged
            | Self::Linked
            | Self::Unlinked
            | Self::Tagged
            | Self::Untagged
            | Self::Deleted
            | Self::Restored
            | Self::CommentEdited
            | Self::CommentDeleted => ActivityVisibility::Internal,
            _ => ActivityVisibility::Public,
        }
    }
}

/// Who sees an activity entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.activity_visibility")]
pub enum ActivityVisibility {
    /// Everyone who may view the ticket.
    #[helpers(color = "green")]
    Public,
    /// Agents only.
    #[helpers(color = "amber")]
    Internal,
}

stored!(ActivityVisibility { Public => "public", Internal => "internal" });

/// The role a comment's author plays on the ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.author_role")]
pub enum AuthorRole {
    /// An agent.
    #[helpers(color = "indigo")]
    Agent,
    /// The requester.
    #[helpers(color = "blue")]
    Requester,
    /// A watcher who is neither.
    #[helpers(color = "sky")]
    Participant,
    /// The system.
    #[helpers(color = "gray")]
    System,
}

stored!(AuthorRole { Agent => "agent", Requester => "requester", Participant => "participant", System => "system" });

/// The automation hooks the lifecycle names a transition for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.automation")]
pub enum Automation {
    /// A ticket was assigned.
    #[helpers(color = "blue")]
    Assigned,
    /// The requester replied while the ticket waited on them.
    #[helpers(color = "amber")]
    RequesterReplied,
    /// The requester replied to a resolved ticket.
    #[helpers(color = "orange")]
    RequesterReopened,
    /// A resolved ticket's auto-close time passed.
    #[helpers(color = "gray")]
    AutoClose,
    /// The ticket was merged into another.
    #[helpers(color = "purple")]
    Merged,
}

stored!(Automation {
    Assigned => "assigned", RequesterReplied => "requester_replied",
    RequesterReopened => "requester_reopened", AutoClose => "auto_close", Merged => "merged",
});

impl Automation {
    /// The status categories the automation may leave.
    #[must_use]
    pub fn sources(self) -> Vec<StatusCategory> {
        match self {
            Self::Assigned => vec![StatusCategory::Open],
            Self::RequesterReplied => vec![StatusCategory::Waiting],
            Self::RequesterReopened | Self::AutoClose => vec![StatusCategory::Resolved],
            Self::Merged => vec![
                StatusCategory::Open,
                StatusCategory::Active,
                StatusCategory::Waiting,
                StatusCategory::Resolved,
            ],
        }
    }

    /// The status categories the automation may enter.
    #[must_use]
    pub fn targets(self) -> Vec<StatusCategory> {
        match self {
            Self::Assigned | Self::RequesterReplied => vec![StatusCategory::Open, StatusCategory::Active],
            Self::RequesterReopened => vec![StatusCategory::Open, StatusCategory::Active, StatusCategory::Waiting],
            Self::AutoClose | Self::Merged => vec![StatusCategory::Closed],
        }
    }
}

/// The type of a custom field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.field_type")]
#[allow(missing_docs)]
pub enum FieldType {
    #[helpers(color = "gray")]
    Text,
    #[helpers(color = "gray")]
    Textarea,
    #[helpers(color = "sky")]
    Email,
    #[helpers(color = "sky")]
    Url,
    #[helpers(color = "indigo")]
    Number,
    #[helpers(color = "indigo")]
    Decimal,
    #[helpers(color = "green")]
    Boolean,
    #[helpers(color = "amber")]
    Date,
    #[serde(rename = "datetime")]
    #[helpers(color = "amber")]
    DateTime,
    #[helpers(color = "purple")]
    Select,
    #[helpers(color = "purple")]
    Multiselect,
}

stored!(FieldType {
    Text => "text", Textarea => "textarea", Email => "email", Url => "url", Number => "number",
    Decimal => "decimal", Boolean => "boolean", Date => "date", DateTime => "datetime",
    Select => "select", Multiselect => "multiselect",
});

impl FieldType {
    /// The attributes type values of this field are stored as.
    #[must_use]
    pub const fn attribute_type(self) -> attributes_for_rust_laravel::AttributeType {
        use attributes_for_rust_laravel::AttributeType;
        match self {
            Self::Text | Self::Textarea | Self::Email | Self::Url | Self::Select => AttributeType::String,
            Self::Number => AttributeType::Integer,
            Self::Decimal => AttributeType::Float,
            Self::Boolean => AttributeType::Boolean,
            Self::Date | Self::DateTime => AttributeType::DateTime,
            Self::Multiselect => AttributeType::Array,
        }
    }

    /// Whether the field is a choice among options.
    #[must_use]
    pub const fn has_options(self) -> bool {
        matches!(self, Self::Select | Self::Multiselect)
    }
}

/// How two tickets are linked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.link_type")]
pub enum LinkType {
    /// Related, both ways.
    #[helpers(color = "gray")]
    RelatesTo,
    /// A duplicate of the related ticket.
    #[helpers(color = "purple")]
    Duplicates,
    /// Blocks the related ticket.
    #[helpers(color = "red")]
    Blocks,
    /// The parent of the related ticket.
    #[helpers(color = "blue")]
    ParentOf,
}

stored!(LinkType { RelatesTo => "relates_to", Duplicates => "duplicates", Blocks => "blocks", ParentOf => "parent_of" });

impl LinkType {
    /// Whether the link reads the same from both ends.
    #[must_use]
    pub const fn is_symmetric(self) -> bool {
        matches!(self, Self::RelatesTo)
    }

    /// Whether links of this type may never close a cycle.
    #[must_use]
    pub const fn is_acyclic(self) -> bool {
        matches!(self, Self::Blocks | Self::ParentOf)
    }

    /// The name of the link seen from the related ticket.
    #[must_use]
    pub const fn inverse(self) -> &'static str {
        match self {
            Self::RelatesTo => "relates_to",
            Self::Duplicates => "duplicated_by",
            Self::Blocks => "blocked_by",
            Self::ParentOf => "child_of",
        }
    }

    /// The label of [`inverse`](Self::inverse) in the current locale.
    #[must_use]
    pub fn inverse_label(self) -> String {
        let key = format!("tickets::enums.link_inverse.{}", self.inverse());
        let line = package_toolkit_for_rust_laravel::translation::trans(&key);
        if line == key { self.inverse().to_owned() } else { line }
    }
}

/// A notification the package sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.notification_type")]
#[allow(missing_docs)]
pub enum NotificationType {
    #[helpers(color = "green")]
    Created,
    #[helpers(color = "indigo")]
    Assigned,
    #[helpers(color = "blue")]
    Replied,
    #[helpers(color = "blue")]
    RequesterReplied,
    #[helpers(color = "amber")]
    NoteAdded,
    #[helpers(color = "amber")]
    Mentioned,
    #[helpers(color = "purple")]
    StatusChanged,
    #[helpers(color = "red")]
    Overdue,
    #[helpers(color = "red")]
    DueSoon,
    #[helpers(color = "purple")]
    Merged,
}

stored!(NotificationType {
    Created => "created", Assigned => "assigned", Replied => "replied",
    RequesterReplied => "requester_replied", NoteAdded => "note_added", Mentioned => "mentioned",
    StatusChanged => "status_changed", Overdue => "overdue", DueSoon => "due_soon", Merged => "merged",
});

impl NotificationType {
    /// Whether requesters (and guest watchers) receive it.
    #[must_use]
    pub const fn reaches_requesters(self) -> bool {
        matches!(self, Self::Created | Self::Replied | Self::StatusChanged | Self::Merged)
    }
}

/// The category a status belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.status_category")]
#[allow(missing_docs)]
pub enum StatusCategory {
    #[helpers(color = "blue")]
    Open,
    #[helpers(color = "indigo")]
    Active,
    #[helpers(color = "amber")]
    Waiting,
    #[helpers(color = "green")]
    Resolved,
    #[helpers(color = "gray")]
    Closed,
}

stored!(StatusCategory { Open => "open", Active => "active", Waiting => "waiting", Resolved => "resolved", Closed => "closed" });

impl StatusCategory {
    /// The categories of a ticket still being worked on.
    #[must_use]
    pub const fn unresolved() -> [Self; 3] {
        [Self::Open, Self::Active, Self::Waiting]
    }

    /// Whether the category is unresolved.
    #[must_use]
    pub const fn is_unresolved(self) -> bool {
        matches!(self, Self::Open | Self::Active | Self::Waiting)
    }
}

/// The shipped intake channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.ticket_channel")]
#[allow(missing_docs)]
pub enum TicketChannel {
    #[helpers(color = "blue")]
    Web,
    #[helpers(color = "amber")]
    Email,
    #[helpers(color = "gray")]
    Api,
    #[helpers(color = "green")]
    Phone,
    #[helpers(color = "purple")]
    Chat,
}

stored!(TicketChannel { Web => "web", Email => "email", Api => "api", Phone => "phone", Chat => "chat" });

/// An operation the API performs (what the fake records).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.ticket_operation")]
#[allow(missing_docs)]
pub enum TicketOperation {
    #[helpers(color = "green")]
    Create,
    #[helpers(color = "gray")]
    Update,
    #[helpers(color = "gray")]
    ChangePriority,
    #[helpers(color = "gray")]
    ChangeCategory,
    #[helpers(color = "gray")]
    SetDueDate,
    #[helpers(color = "gray")]
    ChangeRequester,
    #[helpers(color = "red")]
    Delete,
    #[helpers(color = "green")]
    Restore,
    #[helpers(color = "purple")]
    Transition,
    #[helpers(color = "blue")]
    Reply,
    #[helpers(color = "blue")]
    Note,
    #[helpers(color = "gray")]
    UpdateComment,
    #[helpers(color = "red")]
    DeleteComment,
    #[helpers(color = "indigo")]
    Assign,
    #[helpers(color = "indigo")]
    Unassign,
    #[helpers(color = "indigo")]
    Claim,
    #[helpers(color = "gray")]
    AddWatcher,
    #[helpers(color = "gray")]
    RemoveWatcher,
    #[helpers(color = "gray")]
    AttachTags,
    #[helpers(color = "gray")]
    DetachTags,
    #[helpers(color = "gray")]
    SyncTags,
    #[helpers(color = "gray")]
    Link,
    #[helpers(color = "gray")]
    Unlink,
    #[helpers(color = "purple")]
    Merge,
    #[helpers(color = "gray")]
    AddAttachment,
    #[helpers(color = "red")]
    RemoveAttachment,
    #[helpers(color = "gray")]
    SetFields,
    #[helpers(color = "gray")]
    ForgetFields,
    #[helpers(color = "green")]
    CreateCategory,
    #[helpers(color = "gray")]
    UpdateCategory,
    #[helpers(color = "gray")]
    MoveCategory,
    #[helpers(color = "red")]
    DeleteCategory,
    #[helpers(color = "green")]
    RestoreCategory,
    #[helpers(color = "green")]
    DefineField,
    #[helpers(color = "gray")]
    UpdateField,
    #[helpers(color = "red")]
    DeleteField,
    #[helpers(color = "green")]
    RestoreField,
    #[helpers(color = "red")]
    PruneFields,
    #[helpers(color = "green")]
    CreateTag,
    #[helpers(color = "gray")]
    UpdateTag,
    #[helpers(color = "red")]
    DeleteTag,
    #[helpers(color = "gray")]
    ResolveGuest,
    #[helpers(color = "gray")]
    UpdateGuest,
    #[helpers(color = "gray")]
    ConvertGuest,
    #[helpers(color = "gray")]
    IssueGuestLink,
    #[helpers(color = "red")]
    RevokeGuestAccess,
    #[helpers(color = "gray")]
    Sweep,
}

stored!(TicketOperation {
    Create => "create", Update => "update", ChangePriority => "change_priority",
    ChangeCategory => "change_category", SetDueDate => "set_due_date", ChangeRequester => "change_requester",
    Delete => "delete", Restore => "restore", Transition => "transition", Reply => "reply", Note => "note",
    UpdateComment => "update_comment", DeleteComment => "delete_comment", Assign => "assign",
    Unassign => "unassign", Claim => "claim", AddWatcher => "add_watcher", RemoveWatcher => "remove_watcher",
    AttachTags => "attach_tags", DetachTags => "detach_tags", SyncTags => "sync_tags", Link => "link",
    Unlink => "unlink", Merge => "merge", AddAttachment => "add_attachment",
    RemoveAttachment => "remove_attachment", SetFields => "set_fields", ForgetFields => "forget_fields",
    CreateCategory => "create_category", UpdateCategory => "update_category", MoveCategory => "move_category",
    DeleteCategory => "delete_category", RestoreCategory => "restore_category", DefineField => "define_field",
    UpdateField => "update_field", DeleteField => "delete_field", RestoreField => "restore_field",
    PruneFields => "prune_fields", CreateTag => "create_tag", UpdateTag => "update_tag", DeleteTag => "delete_tag",
    ResolveGuest => "resolve_guest", UpdateGuest => "update_guest", ConvertGuest => "convert_guest",
    IssueGuestLink => "issue_guest_link", RevokeGuestAccess => "revoke_guest_access", Sweep => "sweep",
});

/// The shipped priorities.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.ticket_priority")]
#[allow(missing_docs)]
pub enum TicketPriority {
    #[helpers(color = "gray")]
    Low,
    #[helpers(color = "blue")]
    Normal,
    #[helpers(color = "orange")]
    High,
    #[helpers(color = "red")]
    Urgent,
}

stored!(TicketPriority { Low => "low", Normal => "normal", High => "high", Urgent => "urgent" });

impl TicketPriority {
    /// The sort weight: a higher weight is more urgent.
    #[must_use]
    pub const fn weight(self) -> i64 {
        match self {
            Self::Low => 10,
            Self::Normal => 20,
            Self::High => 30,
            Self::Urgent => 40,
        }
    }
}

/// The shipped ticket statuses (the lifecycle's states).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, Helpers)]
#[serde(rename_all = "snake_case")]
#[helpers(translated_labels = "tickets::enums.ticket_status")]
#[allow(missing_docs)]
pub enum TicketStatus {
    #[helpers(color = "sky")]
    New,
    #[helpers(color = "blue")]
    Open,
    #[helpers(color = "indigo")]
    InProgress,
    #[helpers(color = "amber")]
    Pending,
    #[helpers(color = "orange")]
    OnHold,
    #[helpers(color = "green")]
    Resolved,
    #[helpers(color = "gray")]
    Closed,
}

stored!(TicketStatus {
    New => "new", Open => "open", InProgress => "in_progress", Pending => "pending", OnHold => "on_hold",
    Resolved => "resolved", Closed => "closed",
});

impl TicketStatus {
    /// The status category of this status.
    #[must_use]
    pub const fn category(self) -> StatusCategory {
        match self {
            Self::New | Self::Open => StatusCategory::Open,
            Self::InProgress => StatusCategory::Active,
            Self::Pending | Self::OnHold => StatusCategory::Waiting,
            Self::Resolved => StatusCategory::Resolved,
            Self::Closed => StatusCategory::Closed,
        }
    }
}

impl lifecycle_for_rust_laravel::StateEnum for TicketStatus {}
