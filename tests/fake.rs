//! The fake's own contract: nothing recorded passes every "nothing" assertion, a miss panics
//! with the PHP message, and the remaining recorders (guest links, sweeps) see their calls.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

use std::sync::Arc;

use laravel::testing::prelude::*;
use serde_json::json;
use tickets_for_rust_laravel::data::GuestData;
use tickets_for_rust_laravel::enums::TicketOperation;
use tickets_for_rust_laravel::{TicketsApi, TicketsFake, tickets};

use common::r;

#[test]
fn an_empty_fake_passes_every_nothing_assertion() {
    let fake = TicketsFake::new();
    fake.assert_no_attachment_removed();
    fake.assert_no_category_created();
    fake.assert_no_category_deleted();
    fake.assert_no_category_moved();
    fake.assert_no_category_restored();
    fake.assert_no_category_updated();
    fake.assert_no_comment_deleted();
    fake.assert_no_comment_updated();
    fake.assert_no_due_set();
    fake.assert_no_field_defined();
    fake.assert_no_field_deleted();
    fake.assert_no_field_restored();
    fake.assert_no_field_updated();
    fake.assert_no_fields_forgotten();
    fake.assert_no_fields_pruned();
    fake.assert_no_fields_set();
    fake.assert_no_guest_access_revoked();
    fake.assert_no_guest_converted();
    fake.assert_no_guest_link_issued();
    fake.assert_no_guest_resolved();
    fake.assert_no_guest_updated();
    fake.assert_no_requester_changed();
    fake.assert_no_tag_created();
    fake.assert_no_tag_deleted();
    fake.assert_no_tag_updated();
    fake.assert_no_tags_synced();
    fake.assert_nothing_assigned();
    fake.assert_nothing_attached();
    fake.assert_nothing_categorized();
    fake.assert_nothing_claimed();
    fake.assert_nothing_created();
    fake.assert_nothing_deleted();
    fake.assert_nothing_happened();
    fake.assert_nothing_linked();
    fake.assert_nothing_merged();
    fake.assert_nothing_noted();
    fake.assert_nothing_prioritized();
    fake.assert_nothing_replied();
    fake.assert_nothing_restored();
    fake.assert_nothing_swept();
    fake.assert_nothing_tagged();
    fake.assert_nothing_transitioned();
    fake.assert_nothing_unassigned();
    fake.assert_nothing_unlinked();
    fake.assert_nothing_untagged();
    fake.assert_nothing_unwatched();
    fake.assert_nothing_updated();
    fake.assert_nothing_watched();
    assert!(fake.recorded(None).is_empty());
}

#[test]
#[should_panic(expected = "Expected a [create] ticket operation, but none was recorded.")]
fn a_missing_operation_panics() {
    TicketsFake::new().assert_created(|_| true);
}

#[laravel::test(app = routed)]
async fn links_sweeps_and_guests_are_recorded(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(TicketsFake::new());
    app.swap_as(fake.clone() as Arc<dyn TicketsApi>);
    let grace = common::user("Grace", true).await?;
    let fields = GuestData::new([("name", json!("Gus")), ("email", json!("gus@example.test"))]);
    let guest = tickets().guests().resolve(fields).await?;
    let ticket = tickets()
        .make()
        .subject("Linked")
        .guest(GuestData::new([
            ("name", json!("Gus")),
            ("email", json!("gus@example.test")),
        ]))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let link = tickets().guests().link_for(&ticket, Some(&guest)).await?;
    assert!(link.contains("signature="));
    tickets().for_ticket(&ticket).guest_link(None).await?;
    fake.assert_guest_link_issued(Some(&ticket.reference), Some(guest.id));
    fake.assert_guest_link_issued(None, None);
    tickets().sweep().await?;
    fake.assert_swept(|result| result.overdue == 0);
    assert_eq!(fake.recorded(Some(TicketOperation::Sweep)).len(), 1);
    assert!(
        fake.recorded(None)
            .iter()
            .all(|recorded| !recorded.kind().to_string().is_empty())
    );
    let missed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fake.assert_nothing_happened()));
    assert!(missed.is_err());
    let unmatched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.assert_swept(|result| result.overdue == 99);
    }));
    assert!(unmatched.is_err());
    Ok(())
}

fn routed() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")]).create()
}
