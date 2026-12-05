//! The package's one error type, with the PHP twin's (translated) exception messages and the
//! HTTP status and `code` its JSON API answers with.

use std::collections::BTreeMap;

use attributes_for_rust_laravel::AttributesError;
use comments_for_rust_laravel::CommentsError;
use lifecycle_for_rust_laravel::LifecycleError;
use media_library_for_rust_laravel::MediaError;
use package_toolkit_for_rust_laravel::config::ConfigError;
use package_toolkit_for_rust_laravel::translation;

/// A `tickets::messages.<key>` line with its placeholders.
#[must_use]
pub fn message(key: &str, replace: &[(&str, &str)]) -> String {
    translation::trans_with(&format!("tickets::messages.{key}"), replace)
}

/// Field errors keyed by input name (`fields.serial`), in input order.
pub type FieldErrors = BTreeMap<String, Vec<String>>;

/// Everything the package can refuse.
#[derive(Debug, Clone, thiserror::Error, laravel::errors::Status)]
#[non_exhaustive]
pub enum TicketsError {
    /// A host tried to change or delete an activity entry.
    #[error("{}", message("activity.append_only", &[]))]
    #[status(500)]
    ActivityAppendOnly,

    /// The reference is taken (two projects share a prefix).
    #[error("{}", message("ticket.duplicate_reference", &[("reference", reference)]))]
    #[status(409)]
    DuplicateReference {
        /// The reference.
        reference: String,
    },

    /// No ticket with this reference (or key).
    #[error("{}", message("ticket.not_found", &[("reference", reference)]))]
    #[status(404)]
    TicketNotFound {
        /// The reference or key asked for.
        reference: String,
    },

    /// The ticket is soft-deleted.
    #[error("{}", message("ticket.trashed", &[("reference", reference)]))]
    #[status(409)]
    Trashed {
        /// The reference.
        reference: String,
    },

    /// The ticket is closed and takes no more messages.
    #[error("{}", message("ticket.closed", &[("reference", reference)]))]
    #[status(409)]
    Closed {
        /// The reference.
        reference: String,
    },

    /// Unresolved blockers prevent starting the ticket.
    #[error("{}", message("link.blocked_start", &[("reference", reference), ("blockers", &blockers.join(", "))]))]
    #[status(409)]
    Blocked {
        /// The reference.
        reference: String,
        /// The blocking tickets' references.
        blockers: Vec<String>,
    },

    /// A ticket input message (`ticket.invalid_subject`, `ticket.unknown_channel`, …).
    #[error("{}", message(key, &[]))]
    #[status(422)]
    InvalidTicket {
        /// The `tickets::messages` key.
        key: &'static str,
    },

    /// Validation failed: field errors keyed by input name (the PHP `ValidationException`).
    #[error("{}", validation_message(.0))]
    #[status(422)]
    Validation(FieldErrors),

    /// A field key the ticket's field set does not hold.
    #[error("{}", message("field.unknown", &[("key", key)]))]
    #[status(422)]
    FieldUnknown {
        /// The key.
        key: String,
    },

    /// A requester tried to write an agent-only field.
    #[error("{}", message("field.not_editable", &[("key", key)]))]
    #[status(422)]
    FieldNotEditable {
        /// The key.
        key: String,
    },

    /// A field definition change that its stored values forbid.
    #[error("{}", locked_message(.kind, key, options))]
    #[status(409)]
    FieldLocked {
        /// `type`, `encryption` or `options`.
        kind: &'static str,
        /// The key.
        key: String,
        /// The options still in use.
        options: Vec<String>,
    },

    /// An invalid field definition (`field.invalid_key`, `field.duplicate_key`, …).
    #[error("{}", message(key_message, &[("key", key), ("rule", rule)]))]
    #[status(422)]
    InvalidField {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The field key.
        key: String,
        /// The refused rule, if any.
        rule: String,
    },

    /// A field that cannot filter tickets.
    #[error("{}", message(key_message, &[("key", key)]))]
    #[status(422)]
    FieldNotFilterable {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The field key.
        key: String,
    },

    /// An invalid category operation (`category.cycle`, `category.too_deep`, …).
    #[error("{}", message(key_message, &[("max", &max.to_string()), ("value", value), ("key", value)]))]
    #[status(422)]
    InvalidCategory {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The depth limit, for `category.too_deep`.
        max: usize,
        /// The refused value.
        value: String,
    },

    /// An invalid tag (`tag.invalid_name`, `tag.duplicate`, …).
    #[error("{}", message(key_message, &[("name", value), ("color", value)]))]
    #[status(422)]
    InvalidTag {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The name or colour.
        value: String,
    },

    /// An invalid link (`link.self`, `link.cycle`, …).
    #[error("{}", message(key_message, &[("type", kind), ("reference", reference), ("max", &max.to_string())]))]
    #[status(422)]
    InvalidLink {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The link type.
        kind: String,
        /// The other ticket's reference.
        reference: String,
        /// The depth limit.
        max: usize,
    },

    /// An invalid merge (`merge.same`, `merge.source_closed`, …).
    #[error("{}", message(key_message, &[("reference", reference), ("final", last)]))]
    #[status(422)]
    InvalidMerge {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The ticket's reference.
        reference: String,
        /// The final target of a merged target.
        last: String,
    },

    /// An invalid assignee (`assignee.no_actor`, `assignee.ineligible`, …).
    #[error("{}", message(key_message, &[("class", class)]))]
    #[status(422)]
    InvalidAssignee {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The model's type name.
        class: String,
    },

    /// An invalid project (`project.not_a_project`, `project.invalid_prefix`).
    #[error("{}", message(key_message, &[("class", value), ("prefix", value)]))]
    #[status(422)]
    InvalidProject {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The type name or prefix.
        value: String,
    },

    /// Watching needs an actor.
    #[error("{}", message("watcher.no_actor", &[]))]
    #[status(422)]
    WatcherNoActor,

    /// A guest-field error (`guest.unknown_field`, `guest.identifying_required`, `guest.taken`).
    #[error("{}", message(key_message, &[("field", field)]))]
    #[status(422)]
    InvalidGuest {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The field.
        field: String,
    },

    /// An alias the allow-list does not hold, or a key no row has.
    #[error("{}", alias_message(kind, alias, key.as_deref()))]
    #[status(422)]
    UnknownAlias {
        /// The list: `requesters`, `assignables`, `watchables`, `projects`.
        kind: String,
        /// The alias.
        alias: String,
        /// The missing key, if the alias was known.
        key: Option<String>,
    },

    /// The lifecycle has no such transition.
    #[error("{}", message("lifecycle.unknown_transition", &[("transition", transition)]))]
    #[status(422)]
    UnknownTransition {
        /// The transition.
        transition: String,
    },

    /// A broken ticket lifecycle (boot check).
    #[error("{}", message("lifecycle.broken", &[("class", class), ("problem", problem)]))]
    #[status(500)]
    BrokenLifecycle {
        /// The definition's name.
        class: String,
        /// What is wrong.
        problem: String,
    },

    /// The writer is not a participant (or not an agent, for a note).
    #[error("{}", message(key_message, &[("reference", reference)]))]
    #[status(403)]
    AccessDenied {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The reference.
        reference: String,
    },

    /// A guest link is invalid or expired, or its holder is no recipient.
    #[error("{}", message(key_message, &[("reference", reference)]))]
    #[status(403)]
    GuestAccessDenied {
        /// The `tickets::messages` key.
        key_message: &'static str,
        /// The reference.
        reference: String,
    },

    /// The policy refused.
    #[error("{}", message("http.forbidden", &[]))]
    #[status(403)]
    Forbidden,

    /// A comment that is not part of the ticket.
    #[error("{}", message("conversation.comment_not_found", &[("comment", comment), ("reference", reference)]))]
    #[status(404)]
    CommentNotFound {
        /// The comment key.
        comment: String,
        /// The reference.
        reference: String,
    },

    /// An attachment that is not part of the ticket.
    #[error("{}", message("attachment.not_found", &[("media", media), ("reference", reference)]))]
    #[status(404)]
    AttachmentNotFound {
        /// The media uuid.
        media: String,
        /// The reference.
        reference: String,
    },

    /// A link, category, field or tag record that does not exist.
    #[error("{}", record_message(record, id, reference))]
    #[status(404)]
    RecordNotFound {
        /// `link`, `category`, `field` or `tag`.
        record: &'static str,
        /// The key asked for.
        id: String,
        /// The ticket, for a link.
        reference: String,
    },

    /// A denied lifecycle transition. Every other lifecycle error stays the framework's (its
    /// own status), as PHP rethrows it.
    #[error("{0}")]
    #[status(422)]
    Lifecycle(LifecycleError),

    /// A comment body the conversation refuses (empty, too long, rejected).
    #[error("{0}")]
    #[status(422)]
    Comments(CommentsError),

    /// The conversation is locked: the ticket is closed (`409 ticket_closed`, as in PHP).
    #[error("{0}")]
    #[status(409)]
    CommentsLocked(CommentsError),

    /// A comment action the user may not take (`403 forbidden`).
    #[error("{0}")]
    #[status(403)]
    CommentsForbidden(CommentsError),

    /// A list request the query string allow-list refuses (`400`).
    #[error("{0}")]
    #[status(400)]
    Query(query_builder_for_rust_laravel::QueryBuilderError),

    /// A setting is invalid.
    #[error("{0}")]
    #[status(500)]
    InvalidConfiguration(ConfigError),

    /// A framework failure (database, queue, mail).
    #[error("{0}")]
    #[status(500)]
    Framework(laravel::Error),
}

fn validation_message(errors: &FieldErrors) -> String {
    let all: Vec<&String> = errors.values().flatten().collect();
    let Some(first) = all.first() else {
        return String::from("The given data was invalid.");
    };
    // Laravel's `ValidationException::summarize`.
    match all.len() - 1 {
        0 => (*first).clone(),
        1 => format!("{first} (and 1 more error)"),
        more => format!("{first} (and {more} more errors)"),
    }
}

fn locked_message(kind: &str, key: &str, options: &[String]) -> String {
    match kind {
        "encryption" => message("field.encryption_locked", &[("key", key)]),
        "options" => message(
            "field.options_in_use",
            &[("key", key), ("options", &options.join(", "))],
        ),
        _ => message("field.type_locked", &[("key", key)]),
    }
}

fn alias_message(kind: &str, alias: &str, key: Option<&str>) -> String {
    match key {
        Some(key) => message("alias.missing", &[("kind", kind), ("alias", alias), ("key", key)]),
        None => message("alias.unknown", &[("kind", kind), ("alias", alias)]),
    }
}

fn record_message(record: &str, id: &str, reference: &str) -> String {
    match record {
        "link" => message("link.not_found", &[("link", id), ("reference", reference)]),
        "category" => message("category.not_found", &[("key", id)]),
        "field" => message("field.not_found", &[("id", id)]),
        _ => message("tag.not_found", &[("id", id)]),
    }
}

impl TicketsError {
    /// Lifts a framework error, unwrapping one of ours (or a dependency's) it carries.
    #[must_use]
    pub fn lift(error: laravel::Error) -> Self {
        if let Some(tickets) = error.downcast_ref::<Self>() {
            return tickets.clone();
        }
        if let Some(LifecycleError::TransitionDenied(decision)) = error.downcast_ref::<LifecycleError>() {
            return Self::Lifecycle(LifecycleError::TransitionDenied(decision.clone()));
        }
        if let Some(comments) = error.downcast_ref::<CommentsError>()
            && let Some(mapped) = Self::comments(comments)
        {
            return mapped;
        }
        // Attributes and media errors, and the rest of lifecycle's and comments', are not the
        // API's to answer (PHP rethrows them): they keep their own status, and a 5xx one is
        // reported.
        Self::Framework(error)
    }

    /// A validation failure of one input.
    #[must_use]
    pub fn invalid(name: impl Into<String>, text: impl Into<String>) -> Self {
        let mut errors = FieldErrors::new();
        errors.insert(name.into(), vec![text.into()]);
        Self::Validation(errors)
    }

    /// The JSON API's error code (the PHP `ErrorResponse`).
    #[must_use]
    pub fn code(&self) -> String {
        match self {
            Self::TicketNotFound { .. } => "ticket_not_found".into(),
            Self::CommentNotFound { .. } => "comment_not_found".into(),
            Self::AttachmentNotFound { .. } => "attachment_not_found".into(),
            Self::RecordNotFound { record, .. } => format!("{record}_not_found"),
            Self::Closed { .. } | Self::CommentsLocked(_) => "ticket_closed".into(),
            Self::Trashed { .. } => "ticket_trashed".into(),
            Self::Blocked { .. } => "ticket_blocked".into(),
            Self::FieldLocked { .. } => "field_type_locked".into(),
            Self::DuplicateReference { .. } => "duplicate_reference".into(),
            Self::AccessDenied { .. } => "access_denied".into(),
            Self::GuestAccessDenied { .. } => "guest_link_invalid".into(),
            Self::FieldUnknown { .. } | Self::FieldNotFilterable { .. } => "unknown_field".into(),
            Self::FieldNotEditable { .. } => "field_not_editable".into(),
            Self::UnknownAlias { kind, .. } => match kind.as_str() {
                "requesters" => "unknown_requester_type",
                "assignables" => "unknown_assignee_type",
                "watchables" => "unknown_watcher_type",
                "projects" => "unknown_project_type",
                _ => "unknown_type",
            }
            .into(),
            Self::UnknownTransition { .. } => "unknown_transition".into(),
            Self::InvalidAssignee { .. } => "invalid_assignee".into(),
            Self::InvalidLink { .. } => "invalid_link".into(),
            Self::InvalidMerge { .. } => "invalid_merge".into(),
            Self::InvalidCategory { .. } => "invalid_category".into(),
            Self::InvalidField { .. } => "invalid_field".into(),
            Self::InvalidTag { .. } => "invalid_tag".into(),
            Self::WatcherNoActor => "invalid_watcher".into(),
            Self::InvalidProject { .. } => "invalid_project".into(),
            Self::Forbidden | Self::CommentsForbidden(_) => "forbidden".into(),
            Self::Lifecycle(LifecycleError::TransitionDenied(_)) => "ticket_transition_denied".into(),
            Self::Comments(CommentsError::Rejected) => "comment_rejected".into(),
            Self::Comments(CommentsError::EmptyBody | CommentsError::BodyTooLong { .. }) => {
                "invalid_comment_body".into()
            }
            Self::Validation(_) | Self::InvalidTicket { .. } | Self::InvalidGuest { .. } => "validation_failed".into(),
            _ => "server_error".into(),
        }
    }

    /// The field errors of a validation failure.
    #[must_use]
    pub const fn errors(&self) -> Option<&FieldErrors> {
        match self {
            Self::Validation(errors) => Some(errors),
            _ => None,
        }
    }
}

impl From<laravel::Error> for TicketsError {
    fn from(error: laravel::Error) -> Self {
        Self::lift(error)
    }
}

impl From<ConfigError> for TicketsError {
    fn from(error: ConfigError) -> Self {
        Self::InvalidConfiguration(error)
    }
}

impl TicketsError {
    /// The comments errors the API maps (PHP `ErrorResponse`), with their own status.
    fn comments(error: &CommentsError) -> Option<Self> {
        match error {
            CommentsError::Locked => Some(Self::CommentsLocked(error.clone())),
            CommentsError::Unauthorized => Some(Self::CommentsForbidden(error.clone())),
            CommentsError::Rejected | CommentsError::EmptyBody | CommentsError::BodyTooLong { .. } => {
                Some(Self::Comments(error.clone()))
            }
            _ => None,
        }
    }
}

impl From<LifecycleError> for TicketsError {
    fn from(error: LifecycleError) -> Self {
        match error {
            LifecycleError::Framework(inner) => Self::lift(inner),
            LifecycleError::TransitionDenied(decision) => Self::Lifecycle(LifecycleError::TransitionDenied(decision)),
            other => Self::Framework(other.into()),
        }
    }
}

impl From<CommentsError> for TicketsError {
    fn from(error: CommentsError) -> Self {
        match error {
            CommentsError::Framework(inner) => Self::lift(inner),
            other => Self::comments(&other).unwrap_or_else(|| Self::Framework(other.into())),
        }
    }
}

impl From<AttributesError> for TicketsError {
    fn from(error: AttributesError) -> Self {
        match error {
            AttributesError::Framework(inner) => Self::lift(inner),
            other => Self::Framework(other.into()),
        }
    }
}

impl From<MediaError> for TicketsError {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::Framework(inner) => Self::lift(inner),
            other => Self::Framework(other.into()),
        }
    }
}
