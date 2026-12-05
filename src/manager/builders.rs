//! Fluent builders for a ticket, a category and a field definition.
//!
//! The PHP builders check some input as each method runs; these collect it, and the action
//! behind `create()` / `define()` runs the same checks with the same errors.

use laravel::time::Timestamp;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value};

use super::perform;
use crate::data::{CategoryData, CreateTicket, FieldData, GuestData, Requester, TagInput, Text};
use crate::enums::FieldType;
use crate::error::TicketsError;
use crate::models::{Ticket, TicketCategory, TicketField};
use crate::operation::Operation;

/// Builds a ticket: `tickets().make().subject("…").requester(user).create()`.
#[derive(Debug, Clone, Default)]
pub struct TicketBuilder {
    data: CreateTicket,
}

impl TicketBuilder {
    /// The subject.
    #[must_use]
    pub fn subject(mut self, subject: impl Into<String>) -> Self {
        self.data.subject = subject.into();
        self
    }

    /// The description.
    #[must_use]
    pub fn description(mut self, description: Option<String>) -> Self {
        self.data.description = description;
        self
    }

    /// A registered requester.
    #[must_use]
    pub fn requester(mut self, requester: ModelRef) -> Self {
        self.data.requester = Some(Requester::Party(requester));
        self
    }

    /// A guest requester, found or created from its contact fields.
    #[must_use]
    pub fn guest(mut self, fields: GuestData) -> Self {
        self.data.requester = Some(Requester::Guest(fields));
        self
    }

    /// The category.
    #[must_use]
    pub const fn category(mut self, category: Option<i64>) -> Self {
        self.data.category = category;
        self
    }

    /// The priority (`None`: the category's or the configured default).
    #[must_use]
    pub fn priority(mut self, priority: Option<String>) -> Self {
        self.data.priority = priority;
        self
    }

    /// The project.
    #[must_use]
    pub fn project(mut self, project: Option<ModelRef>) -> Self {
        self.data.project = project;
        self
    }

    /// The assignee (`None`: the assignment strategy's).
    #[must_use]
    pub fn assignee(mut self, assignee: Option<ModelRef>) -> Self {
        self.data.assignee = assignee;
        self
    }

    /// The due date (`None`: the due-date resolver's).
    #[must_use]
    pub const fn due(mut self, at: Option<Timestamp>) -> Self {
        self.data.due_at = at;
        self
    }

    /// The channel (`None`: the configured default).
    #[must_use]
    pub fn channel(mut self, channel: Option<String>) -> Self {
        self.data.channel = channel;
        self
    }

    /// Custom field values (merged over earlier ones).
    #[must_use]
    pub fn fields<K: Into<String>>(mut self, values: impl IntoIterator<Item = (K, Value)>) -> Self {
        self.data
            .fields
            .extend(values.into_iter().map(|(key, value)| (key.into(), value)));
        self
    }

    /// Tags, by name or model; an unknown name is created when free-form tags are on.
    #[must_use]
    pub fn tags<T: Into<TagInput>>(mut self, tags: impl IntoIterator<Item = T>) -> Self {
        self.data.tags.extend(tags.into_iter().map(Into::into));
        self
    }

    /// Who follows the ticket from the start (the requester and the assignee watch on their own).
    #[must_use]
    pub fn watchers(mut self, watchers: impl IntoIterator<Item = ModelRef>) -> Self {
        self.data.watchers.extend(watchers);
        self
    }

    /// Files to attach.
    #[must_use]
    pub fn attach(mut self, files: impl IntoIterator<Item = AddMedia>) -> Self {
        self.data.attachments.extend(files);
        self
    }

    /// Host metadata.
    #[must_use]
    pub fn meta(mut self, meta: Map<String, Value>) -> Self {
        self.data.meta = meta;
        self
    }

    /// Files the ticket with required fields still empty (a draft); they fall due when it
    /// leaves the `fields.defer_required_in` states.
    #[must_use]
    pub const fn defer_required_fields(mut self, defer: bool) -> Self {
        self.data.defer_required_fields = defer;
        self
    }

    /// Files as `actor` (`None`: the authenticated user).
    #[must_use]
    pub fn by(mut self, actor: Option<ModelRef>) -> Self {
        self.data.actor = actor;
        self.data.system = false;
        self
    }

    /// Files as the system.
    #[must_use]
    pub fn as_system(mut self) -> Self {
        self.data.actor = None;
        self.data.system = true;
        self
    }

    /// The collected input.
    ///
    /// # Errors
    ///
    /// [`TicketsError::Validation`] (`requester`) without a requester.
    pub fn data(self) -> Result<CreateTicket, TicketsError> {
        if self.data.requester.is_none() {
            return Err(TicketsError::invalid(
                "requester",
                crate::error::message("ticket.requester_required", &[]),
            ));
        }
        Ok(self.data)
    }

    /// Files the ticket.
    ///
    /// # Errors
    ///
    /// As [`CreateTicket`](crate::actions::tickets::CreateTicket).
    pub async fn create(self) -> Result<Ticket, TicketsError> {
        let data = self.data()?;
        Box::pin(perform(Operation::Create(data))).await?.into_ticket()
    }
}

/// Builds a category: `tickets().categories().make("Billing").under(Some(parent)).create()`.
#[derive(Debug, Clone)]
pub struct CategoryBuilder {
    data: CategoryData,
}

impl CategoryBuilder {
    pub(crate) fn new(name: Text) -> Self {
        Self {
            data: CategoryData::new(name),
        }
    }

    /// The description.
    #[must_use]
    pub fn description(mut self, description: Option<Text>) -> Self {
        self.data.description = description;
        self
    }

    /// The project.
    #[must_use]
    pub fn project(mut self, project: Option<ModelRef>) -> Self {
        self.data.project = project;
        self
    }

    /// The parent category.
    #[must_use]
    pub const fn under(mut self, parent: Option<i64>) -> Self {
        self.data.parent = parent;
        self
    }

    /// The position among its siblings.
    #[must_use]
    pub const fn position(mut self, position: i64) -> Self {
        self.data.position = position;
        self
    }

    /// Whether new tickets may use it.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.data.active = active;
        self
    }

    /// Not for new tickets.
    #[must_use]
    pub const fn inactive(self) -> Self {
        self.active(false)
    }

    /// The defaults its tickets inherit: priority, assignee and due offset (ISO-8601, `P1D`).
    #[must_use]
    pub fn defaults(mut self, priority: Option<String>, assignee: Option<ModelRef>, due_in: Option<String>) -> Self {
        self.data.default_priority = priority;
        self.data.default_assignee = assignee;
        self.data.default_due_in = due_in;
        self
    }

    /// The collected input.
    #[must_use]
    pub fn data(self) -> CategoryData {
        self.data
    }

    /// Creates the category.
    ///
    /// # Errors
    ///
    /// As [`CreateCategory`](crate::actions::categories::CreateCategory).
    pub async fn create(self) -> Result<TicketCategory, TicketsError> {
        Box::pin(perform(Operation::CreateCategory(self.data)))
            .await?
            .into_category()
    }
}

/// Builds a field definition: `tickets().fields().make("order", FieldType::Text).required(true).define()`.
#[derive(Debug, Clone)]
pub struct FieldBuilder {
    data: FieldData,
}

impl FieldBuilder {
    pub(crate) fn new(key: impl Into<String>, kind: FieldType) -> Self {
        Self {
            data: FieldData::new(key, kind),
        }
    }

    /// The label (default: the key as a headline).
    #[must_use]
    pub fn label(mut self, label: impl Into<Text>) -> Self {
        self.data.label = label.into();
        self
    }

    /// The help text.
    #[must_use]
    pub fn help(mut self, help: Option<Text>) -> Self {
        self.data.help = help;
        self
    }

    /// The options of a choice field, as `(value, label)` pairs.
    #[must_use]
    pub fn options<V: Into<String>, L: Into<Text>>(mut self, options: impl IntoIterator<Item = (V, L)>) -> Self {
        self.data.options = options
            .into_iter()
            .map(|(value, label)| (value.into(), label.into()))
            .collect();
        self
    }

    /// Validation rules, from `tickets.fields.allowed_rules`.
    #[must_use]
    pub fn rules<R: Into<String>>(mut self, rules: impl IntoIterator<Item = R>) -> Self {
        self.data.rules = rules.into_iter().map(Into::into).collect();
        self
    }

    /// Whether a value is required.
    #[must_use]
    pub const fn required(mut self, required: bool) -> Self {
        self.data.required = required;
        self
    }

    /// Whether values are stored encrypted.
    #[must_use]
    pub const fn encrypted(mut self, encrypted: bool) -> Self {
        self.data.encrypted = encrypted;
        self
    }

    /// The default value new tickets get.
    #[must_use]
    pub fn default(mut self, value: impl Into<Value>) -> Self {
        self.data.default = Some(value.into());
        self
    }

    /// Whether requesters may set it (an editable field is visible too).
    #[must_use]
    pub const fn requester_editable(mut self, editable: bool) -> Self {
        self.data.requester_editable = editable;
        self.data.requester_visible = self.data.requester_visible || editable;
        self
    }

    /// Whether requesters see it (a hidden field is not editable).
    #[must_use]
    pub const fn requester_visible(mut self, visible: bool) -> Self {
        self.data.requester_visible = visible;
        self.data.requester_editable = self.data.requester_editable && visible;
        self
    }

    /// Agents only: requesters neither see nor set it.
    #[must_use]
    pub const fn agent_only(self) -> Self {
        self.requester_visible(false)
    }

    /// The position.
    #[must_use]
    pub const fn position(mut self, position: i64) -> Self {
        self.data.position = position;
        self
    }

    /// Whether it is in use.
    #[must_use]
    pub const fn active(mut self, active: bool) -> Self {
        self.data.active = active;
        self
    }

    /// Defined but unused.
    #[must_use]
    pub const fn inactive(self) -> Self {
        self.active(false)
    }

    /// The project.
    #[must_use]
    pub fn project(mut self, project: Option<ModelRef>) -> Self {
        self.data.project = project;
        self
    }

    /// The category (its subtree's tickets get it).
    #[must_use]
    pub const fn category(mut self, category: Option<i64>) -> Self {
        self.data.category = category;
        self
    }

    /// The collected input.
    #[must_use]
    pub fn data(self) -> FieldData {
        self.data
    }

    /// Defines the field.
    ///
    /// # Errors
    ///
    /// As [`DefineField`](crate::actions::fields::DefineField).
    pub async fn define(self) -> Result<TicketField, TicketsError> {
        Box::pin(perform(Operation::DefineField(self.data))).await?.into_field()
    }
}
