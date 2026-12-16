use attributes_for_rust_laravel::HasAttributes;
use comments_for_rust_laravel::HasComments;
use laravel::config::Config;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use lifecycle_for_rust_laravel::{LifecycleSubject, Lifecycles};
use media_library_for_rust_laravel::data::Visibility;
use media_library_for_rust_laravel::{HasMedia, MediaBucket, MediaBuckets};
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::config::TicketsConfig;
use crate::enums::StatusCategory;
use crate::keys::{self, HostKey, TicketId};
use crate::lifecycle::TicketState;

/// A ticket. Its `status` belongs to the lifecycle package (the `status` lifecycle); its custom
/// field values to the attributes package; its conversation to the comments package; its files
/// to the media library.
///
/// There are no global scopes in Laravel Rust: `Ticket::query()` sees trashed tickets too. The
/// package's own reads filter with [`Ticket::kept`]; use it (or [`Ticket::only_trashed`]) in
/// your queries.
#[model(morph = "ticket", route_key = "reference")]
pub struct Ticket {
    /// The key ([`TicketId`]: `TICKETS_PRIMARY_KEY_TYPE`).
    pub id: TicketId,
    /// The reference (`TCK-42`).
    pub reference: String,
    /// The number within its sequence.
    pub number: i64,
    /// The sequence (`global` or `<project morph>:<key>`).
    pub sequence_scope: String,
    /// The subject.
    pub subject: String,
    /// The description.
    pub description: Option<String>,
    /// The lifecycle state (written by the lifecycle package only).
    pub status: Option<String>,
    /// The priority value.
    pub priority: String,
    /// The category.
    pub category_id: Option<i64>,
    /// The requester's morph name (a host model or `ticket_guest`).
    pub requester_type: String,
    /// The requester's key.
    pub requester_id: HostKey,
    /// The assignee's morph name.
    pub assignee_type: Option<String>,
    /// The assignee's key.
    pub assignee_id: Option<HostKey>,
    /// When it was assigned.
    pub assigned_at: Option<Timestamp>,
    /// The project's morph name.
    pub project_type: Option<String>,
    /// The project's key.
    pub project_id: Option<HostKey>,
    /// The intake channel.
    pub channel: String,
    /// When it is due.
    pub due_at: Option<Timestamp>,
    /// When the sweep flagged it due soon.
    pub due_soon_notified_at: Option<Timestamp>,
    /// When the sweep flagged it overdue.
    pub overdue_notified_at: Option<Timestamp>,
    /// When an agent first replied.
    pub first_responded_at: Option<Timestamp>,
    /// When it was (last) resolved.
    pub resolved_at: Option<Timestamp>,
    /// When it was closed.
    pub closed_at: Option<Timestamp>,
    /// When anything last happened.
    pub last_activity_at: Option<Timestamp>,
    /// The ticket it was merged into.
    pub merged_into_id: Option<TicketId>,
    /// The guest link version: bumping it revokes every guest link.
    #[default]
    pub guest_access_version: i64,
    /// Free-form metadata.
    pub meta: Option<Value>,
    /// When created.
    pub created_at: Option<Timestamp>,
    /// When last changed.
    pub updated_at: Option<Timestamp>,
    /// When trashed.
    pub deleted_at: Option<Timestamp>,
}

fn pair(kind: Option<&String>, id: Option<HostKey>) -> Option<ModelRef> {
    match (kind, id) {
        (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), keys::host_ref(&id))),
        _ => None,
    }
}

impl Ticket {
    /// Tickets not trashed (the package's reads; `Ticket::query()` is unscoped).
    #[must_use]
    pub fn kept() -> laravel::db::Condition {
        Self::deleted_at.is_null()
    }

    /// Trashed tickets only.
    #[must_use]
    pub fn only_trashed() -> laravel::db::Condition {
        Self::deleted_at.is_not_null()
    }

    /// The ticket as a reference.
    #[must_use]
    pub fn reference_ref(&self) -> ModelRef {
        ModelRef::new(<Self as laravel::model::Model>::META.morph, keys::ticket_ref(&self.id))
    }

    /// The requester.
    #[must_use]
    pub fn requester(&self) -> ModelRef {
        ModelRef::new(self.requester_type.clone(), keys::host_ref(&self.requester_id))
    }

    /// The assignee, if any.
    #[must_use]
    pub fn assignee(&self) -> Option<ModelRef> {
        pair(self.assignee_type.as_ref(), self.assignee_id)
    }

    /// The project, if any.
    #[must_use]
    pub fn project(&self) -> Option<ModelRef> {
        pair(self.project_type.as_ref(), self.project_id)
    }

    /// The state in the ticket lifecycle in use (a host lifecycle's own states too), or `None`
    /// before the ticket has one.
    #[must_use]
    pub fn state(&self) -> Option<TicketState> {
        self.status.as_deref().and_then(TicketState::of)
    }

    /// The status category of the state, in the ticket lifecycle in use.
    #[must_use]
    pub fn status_category(&self) -> Option<StatusCategory> {
        crate::lifecycle::category(self.status.as_deref())
    }

    /// The meta value at the dotted `path` (`None` for the whole map when `path` is `None`).
    #[must_use]
    pub fn meta_at(&self, path: Option<&str>) -> Option<Value> {
        let meta = self
            .meta
            .clone()
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        let Some(path) = path else {
            return Some(meta);
        };
        let mut current = &meta;
        for part in path.split('.') {
            current = match current {
                Value::Object(map) => map.get(part)?,
                Value::Array(list) => list.get(part.parse::<usize>().ok()?)?,
                _ => return None,
            };
        }
        Some(current.clone())
    }

    /// Whether the meta has `path`.
    #[must_use]
    pub fn has_meta(&self, path: &str) -> bool {
        self.meta_at(Some(path)).is_some()
    }

    /// Whether the ticket is still being worked on.
    #[must_use]
    pub fn is_unresolved(&self) -> bool {
        self.status_category().is_some_and(StatusCategory::is_unresolved)
    }

    /// Whether it is resolved.
    #[must_use]
    pub fn is_resolved(&self) -> bool {
        self.status_category() == Some(StatusCategory::Resolved)
    }

    /// Whether it is closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.status_category() == Some(StatusCategory::Closed)
    }

    /// Whether it is past due and unresolved.
    #[must_use]
    pub fn is_overdue(&self) -> bool {
        self.due_at.is_some_and(|due| due < crate::support::dates::now()) && self.is_unresolved()
    }

    /// Whether it was merged into another.
    #[must_use]
    pub const fn is_merged(&self) -> bool {
        self.merged_into_id.is_some()
    }

    /// Whether it has an assignee.
    #[must_use]
    pub const fn is_assigned(&self) -> bool {
        self.assignee_type.is_some()
    }

    /// Whether it is trashed.
    #[must_use]
    pub const fn trashed(&self) -> bool {
        self.deleted_at.is_some()
    }
}

impl SoftDeletable for Ticket {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl LifecycleSubject for Ticket {
    fn lifecycles(lifecycles: &mut Lifecycles) {
        lifecycles.attach("status", &crate::lifecycle::InUse);
    }
}

impl HasComments for Ticket {}

impl HasAttributes for Ticket {}

impl HasMedia for Ticket {
    fn register_media_buckets_with(buckets: &mut MediaBuckets, config: &Config) {
        let settings = config.get::<TicketsConfig>().cloned().unwrap_or_default();
        // The settings were checked when the application booted; a bad value reads its default.
        let disk = settings.disk();
        let mut bucket = MediaBucket::new(settings.bucket().unwrap_or_else(|_| "attachments".to_owned()))
            .with_visibility(Visibility::Private)
            .use_disk(disk.clone())
            .storing_variants_on_disk(disk)
            .max_file_size(settings.max_kilobytes().unwrap_or(10_240) * 1024);
        let mimes = settings.mimes().unwrap_or_default();
        if !mimes.is_empty() {
            bucket = bucket.accepts_mime_types(mimes);
        }
        buckets.add(bucket);
    }
}

/// Builds [`Ticket`] rows (a bare row: no lifecycle state, reference from the factory's own
/// counter). Create tickets through the API to get a reference, status and activity.
#[factory(Ticket)]
pub struct TicketFactory;

impl TicketFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Ticket> {
        let number = fake.unique().number(1..=1_000_000_000_i64);
        create!(Ticket {
            reference: format!("TCK-{number}"),
            number,
            sequence_scope: "factory",
            subject: fake.sentence(),
            priority: "normal",
            requester_type: "user",
            requester_id: keys::placeholder_host(fake),
            channel: "api",
            guest_access_version: 1_i64,
        })
    }

    /// Requested by `requester` (the PHP `requestedBy`).
    #[must_use]
    pub fn requested_by(self, requester: &ModelRef) -> Self {
        let (kind, id) = (requester.kind.clone(), int_key(requester));
        self.state(move |ticket, _| ticket.requester_type(&kind).requester_id(id))
    }

    /// Assigned to `assignee`, now (the PHP `assignedTo`).
    #[must_use]
    pub fn assigned_to(self, assignee: &ModelRef) -> Self {
        let (kind, id) = (assignee.kind.clone(), int_key(assignee));
        self.state(move |ticket, _| {
            ticket
                .assignee_type(Some(kind.clone()))
                .assignee_id(Some(id))
                .assigned_at(Some(crate::support::dates::now()))
        })
    }

    /// In the project `project` (the PHP `inProject`).
    #[must_use]
    pub fn in_project(self, project: &ModelRef) -> Self {
        let (kind, id) = (project.kind.clone(), int_key(project));
        self.state(move |ticket, _| ticket.project_type(Some(kind.clone())).project_id(Some(id)))
    }

    /// Stored directly in the state `status` of the lifecycle in use (the PHP `inStatus`).
    #[must_use]
    pub fn in_status(self, status: &str) -> Self {
        let status = status.to_owned();
        self.state(move |ticket, _| ticket.status(Some(status.clone())))
    }
}

/// A factory's host key: the reference's, else a placeholder (a key of another type can't be
/// stored).
fn int_key(reference: &ModelRef) -> HostKey {
    keys::host(&reference.id).unwrap_or_else(keys::zero_host)
}
