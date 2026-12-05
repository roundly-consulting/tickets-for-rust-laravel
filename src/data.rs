//! The input and output structs of the API (the PHP twin's DTOs).

use indexmap::IndexMap;
use laravel::time::Timestamp;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde::Serialize;
use serde_json::Value;
use translatable_for_rust_laravel::Translations;

use crate::enums::{FieldType, LinkType};
use crate::models::{Ticket, TicketTag};

/// A text given in the current locale or per locale (`{"en": "Hardware", "sk": "Hardvér"}`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Text {
    /// One text, stored under the current locale.
    Plain(String),
    /// One text per locale.
    Locales(Vec<(String, String)>),
}

impl Text {
    /// The stored map: a plain text under the current locale.
    #[must_use]
    pub fn to_translations(&self) -> Translations {
        let pairs: Vec<(String, String)> = match self {
            Self::Plain(text) => vec![(package_toolkit_for_rust_laravel::locale::current(), text.clone())],
            Self::Locales(pairs) => pairs.clone(),
        };
        Translations::from_pairs(pairs.iter().map(|(locale, text)| (locale.as_str(), text.as_str())))
            .unwrap_or_default()
    }

    /// The stored map after writing this text over `current`: a plain text replaces the current
    /// locale only, a map replaces every locale.
    #[must_use]
    pub fn merged_into(&self, current: &Translations) -> Translations {
        match self {
            Self::Plain(text) => {
                let mut merged = current.clone();
                let _ = merged.set(&package_toolkit_for_rust_laravel::locale::current(), Some(text));
                merged
            }
            Self::Locales(_) => self.to_translations(),
        }
    }

    /// Whether any text is non-blank.
    #[must_use]
    pub fn is_filled(&self) -> bool {
        match self {
            Self::Plain(text) => !text.trim().is_empty(),
            Self::Locales(pairs) => pairs.iter().any(|(_, text)| !text.trim().is_empty()),
        }
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        Self::Plain(text.to_owned())
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self::Plain(text)
    }
}

impl<const N: usize> From<[(&str, &str); N]> for Text {
    fn from(pairs: [(&str, &str); N]) -> Self {
        Self::Locales(
            pairs
                .iter()
                .map(|(locale, text)| ((*locale).to_owned(), (*text).to_owned()))
                .collect(),
        )
    }
}

impl From<Vec<(String, String)>> for Text {
    fn from(pairs: Vec<(String, String)>) -> Self {
        Self::Locales(pairs)
    }
}

/// A guest requester's fields (`name`, `email`, …, as configured).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GuestData {
    /// The submitted fields.
    pub fields: IndexMap<String, Value>,
}

impl GuestData {
    /// From `(name, value)` pairs.
    pub fn new<K: Into<String>, V: Into<Value>>(fields: impl IntoIterator<Item = (K, V)>) -> Self {
        Self {
            fields: fields
                .into_iter()
                .map(|(name, value)| (name.into(), value.into()))
                .collect(),
        }
    }
}

/// Who a ticket is for: a host model or a guest.
#[derive(Debug, Clone, PartialEq)]
pub enum Requester {
    /// A registered requester type.
    Party(ModelRef),
    /// A guest, resolved by its identifying fields.
    Guest(GuestData),
}

impl From<ModelRef> for Requester {
    fn from(reference: ModelRef) -> Self {
        Self::Party(reference)
    }
}

impl From<GuestData> for Requester {
    fn from(guest: GuestData) -> Self {
        Self::Guest(guest)
    }
}

/// A new ticket (the PHP `CreateTicketData`).
#[derive(Debug, Clone, Default)]
pub struct CreateTicket {
    /// The subject (1–255 characters).
    pub subject: String,
    /// The requester.
    pub requester: Option<Requester>,
    /// The description.
    pub description: Option<String>,
    /// The category key.
    pub category: Option<i64>,
    /// The priority value (default: the category's, else the configured one).
    pub priority: Option<String>,
    /// The project.
    pub project: Option<ModelRef>,
    /// The assignee (default: the assignment strategy's pick).
    pub assignee: Option<ModelRef>,
    /// The due date (default: the due-date resolver's).
    pub due_at: Option<Timestamp>,
    /// The intake channel (default: the configured one).
    pub channel: Option<String>,
    /// Who files it.
    pub actor: Option<ModelRef>,
    /// Whether the system files it.
    pub system: bool,
    /// Custom field values.
    pub fields: IndexMap<String, Value>,
    /// Tags: names (created when missing and free-form tags are on) or tag models.
    pub tags: Vec<TagInput>,
    /// Watchers besides the automatic ones.
    pub watchers: Vec<ModelRef>,
    /// Files to attach.
    pub attachments: Vec<AddMedia>,
    /// Free-form metadata.
    pub meta: serde_json::Map<String, Value>,
    /// Lets the required fields stay empty for now (a draft).
    pub defer_required_fields: bool,
}

/// Changes to a ticket (the PHP `UpdateTicketData`); `None` leaves a value as it is.
#[derive(Debug, Clone, Default)]
pub struct UpdateTicket {
    /// The subject.
    pub subject: Option<String>,
    /// The description (`Some(None)` clears it).
    pub description: Option<Option<String>>,
    /// The priority.
    pub priority: Option<String>,
    /// The category (`Some(None)` clears it).
    pub category: Option<Option<i64>>,
    /// The due date (`Some(None)` clears it).
    pub due_at: Option<Option<Timestamp>>,
    /// The requester.
    pub requester: Option<Requester>,
    /// The metadata (replaces it).
    pub meta: Option<serde_json::Map<String, Value>>,
}

/// A transition to apply (the PHP `TransitionData`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TransitionData {
    /// The transition name.
    pub transition: String,
    /// The reason.
    pub reason: Option<String>,
    /// The payload.
    pub payload: serde_json::Map<String, Value>,
}

impl TransitionData {
    /// The transition `name`.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            transition: name.into(),
            ..Self::default()
        }
    }

    /// With a reason.
    #[must_use]
    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// With a payload value.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: impl Into<Value>) -> Self {
        self.payload.insert(key.into(), value.into());
        self
    }
}

/// A reply or a note (the PHP `ReplyData`).
#[derive(Debug, Clone, Default)]
pub struct ReplyData {
    /// The body.
    pub body: String,
    /// Files to attach.
    pub attachments: Vec<AddMedia>,
    /// The channel it came through.
    pub channel: Option<String>,
    /// Extra comment metadata.
    pub meta: serde_json::Map<String, Value>,
}

impl ReplyData {
    /// A message with `body`.
    pub fn new(body: impl Into<String>) -> Self {
        Self {
            body: body.into(),
            ..Self::default()
        }
    }
}

/// A new category (the PHP `CategoryData`).
#[derive(Debug, Clone)]
pub struct CategoryData {
    /// The name.
    pub name: Text,
    /// The description.
    pub description: Option<Text>,
    /// The parent category key.
    pub parent: Option<i64>,
    /// The project.
    pub project: Option<ModelRef>,
    /// The position among its siblings.
    pub position: i64,
    /// Whether new tickets may use it.
    pub active: bool,
    /// The default priority of its tickets.
    pub default_priority: Option<String>,
    /// The default assignee of its tickets.
    pub default_assignee: Option<ModelRef>,
    /// The due offset of its tickets (ISO-8601, `P1D`).
    pub default_due_in: Option<String>,
}

impl CategoryData {
    /// A category named `name`.
    pub fn new(name: impl Into<Text>) -> Self {
        Self {
            name: name.into(),
            description: None,
            parent: None,
            project: None,
            position: 0,
            active: true,
            default_priority: None,
            default_assignee: None,
            default_due_in: None,
        }
    }
}

/// Changes to a category; `None` leaves a value, `Some(None)` clears a nullable one.
#[derive(Debug, Clone, Default)]
pub struct UpdateCategory {
    /// The name.
    pub name: Option<Text>,
    /// The description.
    pub description: Option<Option<Text>>,
    /// The position.
    pub position: Option<i64>,
    /// Whether it is active.
    pub active: Option<bool>,
    /// The default priority.
    pub default_priority: Option<Option<String>>,
    /// The default assignee.
    pub default_assignee: Option<Option<ModelRef>>,
    /// The due offset.
    pub default_due_in: Option<Option<String>>,
}

/// A new custom field (the PHP `FieldData`).
#[derive(Debug, Clone)]
// One switch per PHP field option.
#[allow(clippy::struct_excessive_bools)]
pub struct FieldData {
    /// The key (`^[a-z][a-z0-9_]{0,63}$`).
    pub key: String,
    /// The type.
    pub kind: FieldType,
    /// The label.
    pub label: Text,
    /// The help text.
    pub help: Option<Text>,
    /// The choices of a select field: `(value, label)`.
    pub options: Vec<(String, Text)>,
    /// Extra rules (allow-listed).
    pub rules: Vec<String>,
    /// Whether a value is required.
    pub required: bool,
    /// Whether values are stored encrypted.
    pub encrypted: bool,
    /// The default value.
    pub default: Option<Value>,
    /// Whether the requester sees it.
    pub requester_visible: bool,
    /// Whether the requester may set it.
    pub requester_editable: bool,
    /// The position.
    pub position: i64,
    /// Whether it is in use.
    pub active: bool,
    /// The project it belongs to.
    pub project: Option<ModelRef>,
    /// The category it applies under.
    pub category: Option<i64>,
}

impl FieldData {
    /// A field `key` of `kind`, labelled by the key in words.
    pub fn new(key: impl Into<String>, kind: FieldType) -> Self {
        let key = key.into();
        Self {
            label: Text::Plain(crate::support::text::headline(&key)),
            key,
            kind,
            help: None,
            options: Vec::new(),
            rules: Vec::new(),
            required: false,
            encrypted: false,
            default: None,
            requester_visible: true,
            requester_editable: false,
            position: 0,
            active: true,
            project: None,
            category: None,
        }
    }
}

/// Changes to a field definition; `None` leaves a value.
#[derive(Debug, Clone, Default)]
pub struct UpdateField {
    /// The label.
    pub label: Option<Text>,
    /// The help text.
    pub help: Option<Option<Text>>,
    /// The type.
    pub kind: Option<FieldType>,
    /// The choices.
    pub options: Option<Vec<(String, Text)>>,
    /// The rules.
    pub rules: Option<Vec<String>>,
    /// Whether required.
    pub required: Option<bool>,
    /// Whether encrypted.
    pub encrypted: Option<bool>,
    /// The default value.
    pub default: Option<Option<Value>>,
    /// Whether the requester sees it.
    pub requester_visible: Option<bool>,
    /// Whether the requester may set it.
    pub requester_editable: Option<bool>,
    /// The position.
    pub position: Option<i64>,
    /// Whether it is in use.
    pub active: Option<bool>,
}

/// A new tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagData {
    /// The name (1–64 characters).
    pub name: String,
    /// The colour (`#rrggbb`).
    pub color: Option<String>,
    /// The project.
    pub project: Option<ModelRef>,
}

/// Changes to a tag.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateTag {
    /// The name.
    pub name: Option<String>,
    /// The colour (`Some(None)` clears it).
    pub color: Option<Option<String>>,
}

/// What a merge moved.
#[derive(Debug, Clone, Serialize)]
pub struct MergeResult {
    /// The ticket merged away.
    pub source: Ticket,
    /// The ticket it was merged into.
    pub target: Ticket,
    /// The messages moved.
    pub comments: u64,
    /// The attachments moved.
    pub attachments: u64,
}

/// What a due-date sweep flagged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct SweepResult {
    /// Tickets that became overdue.
    pub overdue: u64,
    /// Tickets that became due soon.
    #[serde(rename = "dueSoon")]
    pub due_soon: u64,
}

/// A link as seen from one ticket.
#[derive(Debug, Clone)]
pub struct TicketLinkView {
    /// The link row key.
    pub link: i64,
    /// The other ticket.
    pub ticket: Ticket,
    /// The type.
    pub kind: LinkType,
    /// The label from this side (`blocks` / `is blocked by`).
    pub label: String,
    /// `outgoing` or `incoming`.
    pub direction: &'static str,
}

impl TicketLinkView {
    /// The direction of a link this ticket holds.
    pub const OUTGOING: &'static str = "outgoing";
    /// The direction of a link another ticket holds to this one.
    pub const INCOMING: &'static str = "incoming";
}

/// One `tickets:doctor` finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DoctorCheck {
    /// The section.
    pub section: String,
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// `ok`, `warning` or `error`.
    pub level: String,
}

/// A reference handed out by a sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllocatedReference {
    /// The sequence scope.
    pub scope: String,
    /// The number.
    pub number: i64,
    /// The reference (`SUP-42`).
    pub reference: String,
}

/// A tag given by name or as a row.
#[derive(Debug, Clone)]
pub enum TagInput {
    /// A name: the scope's tag of that slug, created when free-form tags are on.
    Name(String),
    /// A tag row.
    Tag(TicketTag),
}

impl From<&str> for TagInput {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl From<String> for TagInput {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<TicketTag> for TagInput {
    fn from(tag: TicketTag) -> Self {
        Self::Tag(tag)
    }
}

impl From<&TicketTag> for TagInput {
    fn from(tag: &TicketTag) -> Self {
        Self::Tag(tag.clone())
    }
}
