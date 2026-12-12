//! A recording test double for the API (the PHP `Tickets::fake()`).

use std::sync::Mutex;

use laravel::model::Model;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::contract::TicketsApi;
use crate::data::{SweepResult, TagInput};
use crate::enums::{AuthorRole, LinkType, TicketOperation};
use crate::error::TicketsError;
use crate::manager::dispatch;
use crate::models::{Ticket, TicketCategory, TicketGuest};
use crate::operation::{Operation, Outcome};
use crate::support::comments;

/// One recorded operation: what was asked and what it returned.
#[derive(Debug, Clone)]
pub struct RecordedOperation {
    /// The operation, with its input.
    pub operation: Operation,
    /// What it returned.
    pub outcome: Outcome,
}

impl RecordedOperation {
    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> TicketOperation {
        self.operation.kind()
    }

    /// The ticket the operation ran on (or created).
    #[must_use]
    pub fn ticket(&self) -> Option<&Ticket> {
        self.operation.ticket().or_else(|| self.outcome.ticket())
    }

    /// Whether the operation concerns the ticket `reference` (`None`: any).
    #[must_use]
    pub fn concerns(&self, reference: Option<&str>) -> bool {
        reference.is_none_or(|reference| self.ticket().is_some_and(|ticket| ticket.reference == reference))
    }

    fn tag_names(&self) -> Vec<String> {
        let (Operation::AttachTags { tags, .. }
        | Operation::DetachTags { tags, .. }
        | Operation::SyncTags { tags, .. }) = &self.operation
        else {
            return Vec::new();
        };
        tags.iter()
            .map(|tag| match tag {
                TagInput::Name(name) => name.clone(),
                TagInput::Tag(tag) => tag.slug.clone(),
            })
            .collect()
    }

    fn field_keys(&self) -> Vec<String> {
        match &self.operation {
            Operation::SetFields { values, .. } => values.keys().cloned().collect(),
            Operation::ForgetFields { keys, .. } => keys.clone(),
            _ => Vec::new(),
        }
    }

    fn category_id(&self) -> Option<i64> {
        match (&self.operation, &self.outcome) {
            (
                Operation::UpdateCategory { category, .. }
                | Operation::MoveCategory { category, .. }
                | Operation::DeleteCategory { category, .. }
                | Operation::RestoreCategory(category),
                _,
            )
            | (_, Outcome::Category(category)) => Some(category.id),
            _ => None,
        }
    }

    fn field_key(&self) -> Option<&str> {
        match (&self.operation, &self.outcome) {
            (_, Outcome::Field(field))
            | (
                Operation::UpdateField { field, .. } | Operation::DeleteField(field) | Operation::RestoreField(field),
                _,
            ) => Some(&field.key),
            _ => None,
        }
    }

    fn tag_id(&self) -> Option<i64> {
        match (&self.operation, &self.outcome) {
            (Operation::UpdateTag { tag, .. } | Operation::DeleteTag { tag, .. }, _) | (_, Outcome::Tag(tag)) => {
                Some(tag.id)
            }
            _ => None,
        }
    }

    fn guest_id(&self) -> Option<crate::keys::TicketId> {
        match (&self.operation, &self.outcome) {
            (Operation::UpdateGuest { guest, .. } | Operation::ConvertGuest { guest, .. }, _)
            | (_, Outcome::Guest(guest)) => Some(guest.id),
            _ => None,
        }
    }

    fn comment_id(&self) -> Option<i64> {
        match (&self.operation, &self.outcome) {
            (Operation::UpdateComment { comment, .. } | Operation::DeleteComment { comment, .. }, _)
            | (_, Outcome::Comment(comment)) => Some(comment.id),
            _ => None,
        }
    }

    fn published(&self) -> bool {
        matches!(&self.outcome, Outcome::Comment(comment) if comments::is_published(comment))
    }
}

/// The package's API for host tests: every call still runs (as the PHP fake calls its parent)
/// and is recorded once it succeeds, for the `assert_*` helpers.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use laravel::testing::prelude::*;
/// # use tickets_for_rust_laravel::{TicketsApi, TicketsFake};
/// # fn test(app: Application) {
/// let fake = Arc::new(TicketsFake::new());
/// app.swap_as(fake.clone() as Arc<dyn TicketsApi>);
/// // … run the code under test …
/// fake.assert_created(|ticket| ticket.subject == "Printer on fire");
/// # }
/// ```
#[derive(Debug, Default)]
pub struct TicketsFake {
    recorded: Mutex<Vec<RecordedOperation>>,
}

#[async_trait]
impl TicketsApi for TicketsFake {
    async fn perform(&self, operation: Operation) -> Result<Outcome, TicketsError> {
        let outcome = dispatch::run(operation.clone()).await?;
        self.recorded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(RecordedOperation {
                operation,
                outcome: outcome.clone(),
            });
        Ok(outcome)
    }
}

/// Generates the `assert_<x>(ticket)` / `assert_<none>()` pairs filtered by ticket only.
macro_rules! ticket_asserts {
    ($($kind:ident => $yes:ident, $no:ident;)*) => {
        $(
            #[doc = concat!("A `", stringify!($kind), "` operation ran (on the ticket `reference`, when given).")]
            ///
            /// # Panics
            ///
            /// When none matched.
            pub fn $yes(&self, reference: Option<&str>) {
                self.assert_matching(TicketOperation::$kind, |recorded| recorded.concerns(reference));
            }

            #[doc = concat!("No `", stringify!($kind), "` operation ran.")]
            ///
            /// # Panics
            ///
            /// When one did.
            pub fn $no(&self) {
                self.assert_not_recorded(TicketOperation::$kind);
            }
        )*
    };
}

/// Generates the pairs filtered by a row key read off the record.
macro_rules! keyed_asserts {
    ($($kind:ident($key:ty, $read:ident) => $yes:ident, $no:ident;)*) => {
        $(
            #[doc = concat!("A `", stringify!($kind), "` operation ran (on the given row, when given).")]
            ///
            /// # Panics
            ///
            /// When none matched.
            pub fn $yes(&self, key: Option<$key>) {
                self.assert_matching(TicketOperation::$kind, |recorded| key.is_none_or(|key| recorded.$read() == Some(key)));
            }

            #[doc = concat!("No `", stringify!($kind), "` operation ran.")]
            ///
            /// # Panics
            ///
            /// When one did.
            pub fn $no(&self) {
                self.assert_not_recorded(TicketOperation::$kind);
            }
        )*
    };
}

impl TicketsFake {
    /// A fake with nothing recorded.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Every recorded operation, optionally of one kind, in call order.
    #[must_use]
    pub fn recorded(&self, kind: Option<TicketOperation>) -> Vec<RecordedOperation> {
        self.recorded
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|recorded| kind.is_none_or(|kind| recorded.kind() == kind))
            .cloned()
            .collect()
    }

    /// An operation of `kind` ran and one matched `check`.
    ///
    /// # Panics
    ///
    /// When none ran or none matched.
    pub fn assert_matching(&self, kind: TicketOperation, check: impl Fn(&RecordedOperation) -> bool) {
        let recorded = self.recorded(Some(kind));
        assert!(
            !recorded.is_empty(),
            "Expected a [{kind}] ticket operation, but none was recorded."
        );
        assert!(
            recorded.iter().any(check),
            "A [{kind}] ticket operation was recorded, but none matched."
        );
    }

    /// An operation of `kind` ran.
    ///
    /// # Panics
    ///
    /// When none did.
    pub fn assert_recorded(&self, kind: TicketOperation) {
        self.assert_matching(kind, |_| true);
    }

    /// No operation of `kind` ran.
    ///
    /// # Panics
    ///
    /// When one did.
    pub fn assert_not_recorded(&self, kind: TicketOperation) {
        let count = self.recorded(Some(kind)).len();
        assert_eq!(
            count, 0,
            "Expected no [{kind}] ticket operation, but {count} were recorded."
        );
    }

    /// Nothing ran.
    ///
    /// # Panics
    ///
    /// When anything did.
    pub fn assert_nothing_happened(&self) {
        let count = self.recorded(None).len();
        assert_eq!(count, 0, "Expected no ticket operations, but {count} were recorded.");
    }

    /// A ticket was created and `check` accepts it.
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_created(&self, check: impl Fn(&Ticket) -> bool) {
        self.assert_matching(TicketOperation::Create, |recorded| {
            recorded.outcome.ticket().is_some_and(&check)
        });
    }

    /// No ticket was created.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_nothing_created(&self) {
        self.assert_not_recorded(TicketOperation::Create);
    }

    ticket_asserts! {
        Update => assert_updated, assert_nothing_updated;
        SetDueDate => assert_due_set, assert_no_due_set;
        ChangeRequester => assert_requester_changed, assert_no_requester_changed;
        Delete => assert_deleted, assert_nothing_deleted;
        Restore => assert_restored, assert_nothing_restored;
        Note => assert_noted, assert_nothing_noted;
        Unassign => assert_unassigned, assert_nothing_unassigned;
        Claim => assert_claimed, assert_nothing_claimed;
        AddAttachment => assert_attached, assert_nothing_attached;
        RemoveAttachment => assert_attachment_removed, assert_no_attachment_removed;
        RevokeGuestAccess => assert_guest_access_revoked, assert_no_guest_access_revoked;
    }

    keyed_asserts! {
        UpdateComment(i64, comment_id) => assert_comment_updated, assert_no_comment_updated;
        DeleteComment(i64, comment_id) => assert_comment_deleted, assert_no_comment_deleted;
        UpdateCategory(i64, category_id) => assert_category_updated, assert_no_category_updated;
        MoveCategory(i64, category_id) => assert_category_moved, assert_no_category_moved;
        DeleteCategory(i64, category_id) => assert_category_deleted, assert_no_category_deleted;
        RestoreCategory(i64, category_id) => assert_category_restored, assert_no_category_restored;
        DefineField(&str, field_key) => assert_field_defined, assert_no_field_defined;
        UpdateField(&str, field_key) => assert_field_updated, assert_no_field_updated;
        DeleteField(&str, field_key) => assert_field_deleted, assert_no_field_deleted;
        RestoreField(&str, field_key) => assert_field_restored, assert_no_field_restored;
        UpdateTag(i64, tag_id) => assert_tag_updated, assert_no_tag_updated;
        DeleteTag(i64, tag_id) => assert_tag_deleted, assert_no_tag_deleted;
        UpdateGuest(crate::keys::TicketId, guest_id) => assert_guest_updated, assert_no_guest_updated;
        ConvertGuest(crate::keys::TicketId, guest_id) => assert_guest_converted, assert_no_guest_converted;
    }

    /// The priority changed (on `reference`, to `priority`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_prioritized(&self, reference: Option<&str>, priority: Option<&str>) {
        self.assert_matching(TicketOperation::ChangePriority, |recorded| {
            recorded.concerns(reference)
                && priority.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::ChangePriority { priority, .. } if priority == expected),
                )
        });
    }

    /// No priority changed.
    ///
    /// # Panics
    ///
    /// When one did.
    pub fn assert_nothing_prioritized(&self) {
        self.assert_not_recorded(TicketOperation::ChangePriority);
    }

    /// The category changed (on `reference`, to `category`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_categorized(&self, reference: Option<&str>, category: Option<i64>) {
        self.assert_matching(TicketOperation::ChangeCategory, |recorded| {
            recorded.concerns(reference)
                && category.is_none_or(|expected| {
                    matches!(&recorded.operation, Operation::ChangeCategory { category, .. } if *category == Some(expected))
                })
        });
    }

    /// No category changed.
    ///
    /// # Panics
    ///
    /// When one did.
    pub fn assert_nothing_categorized(&self) {
        self.assert_not_recorded(TicketOperation::ChangeCategory);
    }

    fn transitions(&self) -> Vec<RecordedOperation> {
        self.recorded(None)
            .into_iter()
            .filter(|recorded| match &recorded.operation {
                Operation::Transition { .. } => true,
                Operation::Reply { transition, .. } => transition.is_some(),
                _ => false,
            })
            .collect()
    }

    /// A transition applied (on `reference`, named `transition`, when given). A reply's
    /// transition counts when the reply published (it applied exactly then); a held reply's
    /// does not, and neither does an automation.
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_transitioned(&self, reference: Option<&str>, transition: Option<&str>) {
        let candidates = self.transitions();
        assert!(
            !candidates.is_empty(),
            "Expected a [transition] ticket operation, but none was recorded."
        );
        assert!(
            candidates.iter().any(|recorded| {
                let name = match &recorded.operation {
                    Operation::Transition { data, .. } => Some(data.transition.as_str()),
                    Operation::Reply { transition, .. } => transition.as_ref().map(|data| data.transition.as_str()),
                    _ => None,
                };
                recorded.concerns(reference)
                    && transition.is_none_or(|expected| name == Some(expected))
                    && (recorded.kind() == TicketOperation::Transition || recorded.published())
            }),
            "A [transition] ticket operation was recorded, but none matched."
        );
    }

    /// No transition applied, neither directly nor by a published reply.
    ///
    /// # Panics
    ///
    /// When one did.
    pub fn assert_nothing_transitioned(&self) {
        let count = self
            .transitions()
            .iter()
            .filter(|recorded| recorded.kind() == TicketOperation::Transition || recorded.published())
            .count();
        assert_eq!(
            count, 0,
            "Expected no [transition] ticket operation, but {count} were recorded."
        );
    }

    /// A reply was posted (on `reference`, with the author `role`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_replied(&self, reference: Option<&str>, role: Option<AuthorRole>) {
        self.assert_matching(TicketOperation::Reply, |recorded| {
            recorded.concerns(reference)
                && role.is_none_or(
                    |expected| matches!(&recorded.outcome, Outcome::Comment(comment) if comments::role(comment) == Some(expected)),
                )
        });
    }

    /// No reply was posted.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_nothing_replied(&self) {
        self.assert_not_recorded(TicketOperation::Reply);
    }

    /// The ticket was assigned (on `reference`, to `assignee`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_assigned(&self, reference: Option<&str>, assignee: Option<&ModelRef>) {
        self.assert_matching(TicketOperation::Assign, |recorded| {
            recorded.concerns(reference)
                && assignee.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::Assign { assignee, .. } if same(assignee, expected)),
                )
        });
    }

    /// Nothing was assigned.
    ///
    /// # Panics
    ///
    /// When something was.
    pub fn assert_nothing_assigned(&self) {
        self.assert_not_recorded(TicketOperation::Assign);
    }

    /// A watcher was added (on `reference`, `watcher`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_watched(&self, reference: Option<&str>, watcher: Option<&ModelRef>) {
        self.assert_matching(TicketOperation::AddWatcher, |recorded| {
            recorded.concerns(reference)
                && watcher.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::AddWatcher { watcher, .. } if same(watcher, expected)),
                )
        });
    }

    /// No watcher was added.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_nothing_watched(&self) {
        self.assert_not_recorded(TicketOperation::AddWatcher);
    }

    /// A watcher was removed (on `reference`, `watcher`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_unwatched(&self, reference: Option<&str>, watcher: Option<&ModelRef>) {
        self.assert_matching(TicketOperation::RemoveWatcher, |recorded| {
            recorded.concerns(reference)
                && watcher.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::RemoveWatcher { watcher, .. } if same(watcher, expected)),
                )
        });
    }

    /// No watcher was removed.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_nothing_unwatched(&self) {
        self.assert_not_recorded(TicketOperation::RemoveWatcher);
    }

    fn assert_tags(&self, kind: TicketOperation, reference: Option<&str>, tag: Option<&str>) {
        self.assert_matching(kind, |recorded| {
            recorded.concerns(reference) && tag.is_none_or(|tag| recorded.tag_names().iter().any(|name| name == tag))
        });
    }

    /// Tags were attached (on `reference`, including `tag` by name or slug, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_tagged(&self, reference: Option<&str>, tag: Option<&str>) {
        self.assert_tags(TicketOperation::AttachTags, reference, tag);
    }

    /// No tags were attached.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_nothing_tagged(&self) {
        self.assert_not_recorded(TicketOperation::AttachTags);
    }

    /// Tags were detached (on `reference`, including `tag`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_untagged(&self, reference: Option<&str>, tag: Option<&str>) {
        self.assert_tags(TicketOperation::DetachTags, reference, tag);
    }

    /// No tags were detached.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_nothing_untagged(&self) {
        self.assert_not_recorded(TicketOperation::DetachTags);
    }

    /// Tags were synced (on `reference`, including `tag`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_tags_synced(&self, reference: Option<&str>, tag: Option<&str>) {
        self.assert_tags(TicketOperation::SyncTags, reference, tag);
    }

    /// No tags were synced.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_no_tags_synced(&self) {
        self.assert_not_recorded(TicketOperation::SyncTags);
    }

    /// Tickets were linked (from `reference`, of `kind`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_linked(&self, reference: Option<&str>, kind: Option<LinkType>) {
        self.assert_matching(TicketOperation::Link, |recorded| {
            recorded.concerns(reference)
                && kind.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::Link { kind, .. } if *kind == expected),
                )
        });
    }

    /// No tickets were linked.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_nothing_linked(&self) {
        self.assert_not_recorded(TicketOperation::Link);
    }

    /// Tickets were unlinked (from `reference`, of `kind`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_unlinked(&self, reference: Option<&str>, kind: Option<LinkType>) {
        self.assert_matching(TicketOperation::Unlink, |recorded| {
            recorded.concerns(reference)
                && kind.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::Unlink { kind, .. } if *kind == expected),
                )
        });
    }

    /// No tickets were unlinked.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_nothing_unlinked(&self) {
        self.assert_not_recorded(TicketOperation::Unlink);
    }

    /// A ticket was merged (`source` into `target`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_merged(&self, source: Option<&str>, target: Option<&str>) {
        self.assert_matching(TicketOperation::Merge, |recorded| {
            recorded.concerns(source)
                && target.is_none_or(
                    |expected| matches!(&recorded.operation, Operation::Merge { target, .. } if target.reference == expected),
                )
        });
    }

    /// Nothing was merged.
    ///
    /// # Panics
    ///
    /// When something was.
    pub fn assert_nothing_merged(&self) {
        self.assert_not_recorded(TicketOperation::Merge);
    }

    /// Field values were written (on `reference`, including `key`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_fields_set(&self, reference: Option<&str>, key: Option<&str>) {
        self.assert_matching(TicketOperation::SetFields, |recorded| {
            recorded.concerns(reference) && key.is_none_or(|key| recorded.field_keys().iter().any(|given| given == key))
        });
    }

    /// No field values were written.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_no_fields_set(&self) {
        self.assert_not_recorded(TicketOperation::SetFields);
    }

    /// Field values were cleared (on `reference`, including `key`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_fields_forgotten(&self, reference: Option<&str>, key: Option<&str>) {
        self.assert_matching(TicketOperation::ForgetFields, |recorded| {
            recorded.concerns(reference) && key.is_none_or(|key| recorded.field_keys().iter().any(|given| given == key))
        });
    }

    /// No field values were cleared.
    ///
    /// # Panics
    ///
    /// When some were.
    pub fn assert_no_fields_forgotten(&self) {
        self.assert_not_recorded(TicketOperation::ForgetFields);
    }

    /// A category was created and `check` accepts it.
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_category_created(&self, check: impl Fn(&TicketCategory) -> bool) {
        self.assert_matching(
            TicketOperation::CreateCategory,
            |recorded| matches!(&recorded.outcome, Outcome::Category(category) if check(category)),
        );
    }

    /// No category was created.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_no_category_created(&self) {
        self.assert_not_recorded(TicketOperation::CreateCategory);
    }

    /// Orphan field values were pruned (with `dry_run` / `chunk`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_fields_pruned(&self, dry_run: Option<bool>, chunk: Option<u64>) {
        self.assert_matching(TicketOperation::PruneFields, |recorded| {
            matches!(&recorded.operation, Operation::PruneFields { dry_run: given, chunk: size }
                if dry_run.is_none_or(|expected| *given == expected) && chunk.is_none_or(|expected| *size == expected))
        });
    }

    /// No pruning ran.
    ///
    /// # Panics
    ///
    /// When one did.
    pub fn assert_no_fields_pruned(&self) {
        self.assert_not_recorded(TicketOperation::PruneFields);
    }

    /// A tag was created (named `name`, when given).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_tag_created(&self, name: Option<&str>) {
        self.assert_matching(TicketOperation::CreateTag, |recorded| {
            name.is_none_or(|expected| matches!(&recorded.outcome, Outcome::Tag(tag) if tag.name == expected))
        });
    }

    /// No tag was created.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_no_tag_created(&self) {
        self.assert_not_recorded(TicketOperation::CreateTag);
    }

    /// A guest was resolved and `check` accepts it.
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_guest_resolved(&self, check: impl Fn(&TicketGuest) -> bool) {
        self.assert_matching(
            TicketOperation::ResolveGuest,
            |recorded| matches!(&recorded.outcome, Outcome::Guest(guest) if check(guest)),
        );
    }

    /// No guest was resolved.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_no_guest_resolved(&self) {
        self.assert_not_recorded(TicketOperation::ResolveGuest);
    }

    /// A guest link was issued (for `reference`, to the guest `guest`, when given; without an
    /// explicit recipient the link went to the ticket's guest requester).
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_guest_link_issued(&self, reference: Option<&str>, guest: Option<crate::keys::TicketId>) {
        let morph = <TicketGuest as Model>::META.morph;
        self.assert_matching(TicketOperation::IssueGuestLink, |recorded| {
            let Operation::IssueGuestLink {
                ticket,
                guest: recipient,
            } = &recorded.operation
            else {
                return false;
            };
            let recipient = recipient
                .clone()
                .or_else(|| (ticket.requester_type == morph).then(|| ModelRef::new(morph, ticket.requester_id)));
            recorded.concerns(reference)
                && guest.is_none_or(|expected| {
                    recipient.is_some_and(|recipient| same(&recipient, &ModelRef::new(morph, expected)))
                })
        });
    }

    /// No guest link was issued.
    ///
    /// # Panics
    ///
    /// When one was.
    pub fn assert_no_guest_link_issued(&self) {
        self.assert_not_recorded(TicketOperation::IssueGuestLink);
    }

    /// The due sweep ran and `check` accepts its result.
    ///
    /// # Panics
    ///
    /// When none matched.
    pub fn assert_swept(&self, check: impl Fn(&SweepResult) -> bool) {
        self.assert_matching(
            TicketOperation::Sweep,
            |recorded| matches!(&recorded.outcome, Outcome::Sweep(result) if check(result)),
        );
    }

    /// The due sweep did not run.
    ///
    /// # Panics
    ///
    /// When it did.
    pub fn assert_nothing_swept(&self) {
        self.assert_not_recorded(TicketOperation::Sweep);
    }
}

/// Whether two references name the same row (`5` and `"5"` do, a ULID in either case does).
fn same(left: &ModelRef, right: &ModelRef) -> bool {
    let canonical = crate::keys::ref_json(&left.id);
    left.kind == right.kind
        && (left.id == right.id || (!canonical.is_null() && canonical == crate::keys::ref_json(&right.id)))
}
