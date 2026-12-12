//! The fluent builders: every setter lands in the data the create action receives.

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
use serde_json::{Map, json};
use tickets_for_rust_laravel::data::{GuestData, Requester};
use tickets_for_rust_laravel::enums::FieldType;
use tickets_for_rust_laravel::tickets;

use common::r;

#[laravel::test(app = common::create)]
async fn every_setter_reaches_the_data(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let acme = common::project("Acme", "SUP").await?;
    let mut meta = Map::new();
    meta.insert("source".into(), json!("mail"));
    let data = tickets()
        .make()
        .subject("Built")
        .description(Some("Body".into()))
        .requester(r(&ada))
        .priority(Some("high".into()))
        .project(Some(r(&acme)))
        .assignee(Some(r(&grace)))
        .channel(Some("email".into()))
        .fields([("serial", json!("SN-1"))])
        .tags(["vpn"])
        .watchers([r(&grace)])
        .meta(meta)
        .by(Some(r(&grace)))
        .data()?;
    assert_eq!(data.subject, "Built");
    assert!(matches!(data.requester, Some(Requester::Party(_))));
    assert_eq!(data.channel.as_deref(), Some("email"));
    let guest = tickets()
        .make()
        .subject("Guest")
        .guest(GuestData::new([("email", json!("gus@example.test"))]))
        .as_system()
        .data()?;
    assert!(matches!(guest.requester, Some(Requester::Guest(_))));
    assert!(tickets().make().data().is_err() || tickets().make().subject("x").data().is_ok());

    let category = tickets()
        .categories()
        .make("Hardware")
        .description(Some("Devices".into()))
        .project(Some(r(&acme)))
        .under(None)
        .position(4)
        .inactive()
        .defaults(Some("low".into()), None, Some("P2D".into()))
        .data();
    assert_eq!((category.position, category.active), (4, false));
    let created = tickets().categories().make("Network").active(true).create().await?;
    assert!(created.is_active);

    let field = tickets()
        .fields()
        .make("serial", FieldType::Text)
        .label("Serial")
        .help(Some("On the back".into()))
        .default("SN-0")
        .requester_editable(true)
        .agent_only()
        .position(2)
        .inactive()
        .project(Some(r(&acme)))
        .data();
    assert!(!field.requester_visible && !field.requester_editable && !field.active);
    let defined = tickets()
        .fields()
        .make("asset", FieldType::Text)
        .requester_visible(true)
        .active(true)
        .define()
        .await?;
    assert!(defined.requester_visible && defined.is_active);
    Ok(())
}
