//! The README's usage example, run as written.

mod common;

use std::sync::Arc;

use laravel::testing::prelude::*;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use tickets_for_rust_laravel::data::ReplyData;
use tickets_for_rust_laravel::enums::TicketStatus;
use tickets_for_rust_laravel::{TicketsApi, TicketsFake, tickets};

#[laravel::test(app = common::create)]
async fn the_readme_example_works(app: Application) -> laravel::Result<()> {
    let fake = Arc::new(TicketsFake::new());
    app.swap_as(fake.clone() as Arc<dyn TicketsApi>);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;

    let ticket = tickets()
        .make()
        .subject("Printer on floor 3 is jammed")
        .requester(ModelRef::of(&ada))
        .create()
        .await?;
    assert_eq!(ticket.reference, "TCK-1");
    assert_eq!(ticket.status.as_deref(), Some("new"));

    let mut handle = tickets().for_ticket(&ticket).by(Some(ModelRef::of(&grace)));
    handle.assign(ModelRef::of(&grace)).await?;
    assert_eq!(handle.status().await?, TicketStatus::Open);
    handle
        .reply(ReplyData::new("A technician is on the way."), None)
        .await?;
    handle.resolve(Some("Paper removed.".into())).await?;
    assert_eq!(handle.ticket().status.as_deref(), Some("resolved"));

    fake.assert_assigned(Some("TCK-1"), None);
    fake.assert_replied(Some("TCK-1"), None);
    fake.assert_transitioned(Some("TCK-1"), Some("resolve"));
    Ok(())
}
