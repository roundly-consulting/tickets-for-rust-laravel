//! Guest requesters (the PHP `TicketGuest` flow): validation of the configured fields, the
//! identifying-value match, updates, watchers holding links, and conversion to a user.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
mod common;

use laravel::testing::prelude::*;
use serde_json::json;
use tickets_for_rust_laravel::data::{GuestData, ReplyData};
use tickets_for_rust_laravel::{TicketsError, tickets};

use common::r;

fn guest(fields: &[(&str, serde_json::Value)]) -> GuestData {
    GuestData::new(fields.iter().map(|(name, value)| (*name, value.clone())))
}

fn keys(result: Result<impl std::fmt::Debug, TicketsError>) -> Vec<String> {
    match result {
        Err(TicketsError::Validation(errors)) => errors.keys().cloned().collect(),
        other => vec![format!("{other:?}")],
    }
}

#[laravel::test(app = common::create)]
async fn guest_fields_are_validated(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let guests = tickets().guests();
    assert_eq!(
        keys(
            guests
                .resolve(guest(&[("name", json!("Gus")), ("shoe", json!(42))]))
                .await
        ),
        vec!["fields.shoe".to_owned()]
    );
    assert_eq!(
        keys(
            guests
                .resolve(guest(&[("name", json!("Gus")), ("email", json!("not mail"))]))
                .await
        ),
        vec!["fields.email".to_owned()]
    );
    assert_eq!(
        keys(guests.resolve(guest(&[("email", json!("gus@example.test"))])).await),
        vec!["fields.name".to_owned()]
    );
    assert_eq!(
        keys(guests.resolve(guest(&[("name", json!("Gus"))])).await),
        vec!["fields.email".to_owned()],
        "one identifying field is required"
    );
    assert_eq!(
        keys(
            tickets()
                .make()
                .subject("Bad guest")
                .guest(guest(&[("name", json!("Gus")), ("phone", json!("x".repeat(40)))]))
                .as_system()
                .create()
                .await
        ),
        vec!["guest.phone".to_owned()]
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn an_identifying_value_finds_the_same_guest(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let guests = tickets().guests();
    let gus = guests
        .resolve(guest(&[
            ("name", json!("Gus")),
            ("email", json!("Gus@Example.test")),
            ("phone", json!("555 0100")),
        ]))
        .await?;
    let again = guests
        .resolve(guest(&[
            ("name", json!("Gus Grey")),
            ("email", json!("gus@example.test")),
        ]))
        .await?;
    assert_eq!(again.id, gus.id);
    let by_phone = guests
        .resolve(guest(&[("name", json!("G")), ("phone", json!("555 0100"))]))
        .await?;
    assert_eq!(by_phone.id, gus.id);
    assert!(
        guests
            .find(&guest(&[("email", json!("nobody@example.test"))]))
            .await?
            .is_none()
    );

    let ann = guests
        .resolve(guest(&[("name", json!("Ann")), ("email", json!("ann@example.test"))]))
        .await?;
    // Another guest's address can't be taken over.
    assert!(
        guests
            .update(&ann, guest(&[("email", json!("gus@example.test"))]))
            .await
            .is_err()
    );
    let ann = guests.update(&ann, guest(&[("phone", json!("5550199"))])).await?;
    assert!(
        guests
            .find(&guest(&[("phone", json!("5550199"))]))
            .await?
            .is_some_and(|found| found.id == ann.id)
    );
    Ok(())
}

#[laravel::test(app = routed)]
async fn guest_watchers_hold_links_and_guests_convert(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let grace = common::user("Grace", true).await?;
    let ada = common::user("Ada", false).await?;
    let gus = tickets()
        .guests()
        .resolve(guest(&[("name", json!("Gus")), ("email", json!("gus@example.test"))]))
        .await?;
    let ticket = tickets()
        .make()
        .subject("Shared")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    let handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.watchers().add(r(&gus)).await?;
    let link = tickets().guests().link_for(&ticket, Some(&gus)).await?;
    assert!(link.contains("signature="));
    let own = tickets()
        .make()
        .subject("Mine")
        .guest(guest(&[("name", json!("Gus")), ("email", json!("gus@example.test"))]))
        .as_system()
        .create()
        .await?;
    tickets()
        .for_ticket(&own)
        .by(Some(r(&grace)))
        .reply(ReplyData::new("Hello Gus."), None)
        .await?;
    let other = tickets()
        .guests()
        .resolve(guest(&[("name", json!("Ann")), ("email", json!("ann@example.test"))]))
        .await?;
    assert!(tickets().guests().link_for(&own, Some(&other)).await.is_err());

    // Conversion moves the guest's tickets and watches to the user.
    let converted = tickets().guests().convert(&gus, r(&ada)).await?;
    assert!(converted >= 1);
    let own = tickets().find(&own.reference, false).await?.expect("kept");
    assert_eq!(own.requester(), r(&ada));
    Ok(())
}

fn routed() -> Application {
    common::configure_with(&[("TICKETS_ROUTES", "on")]).create()
}
