//! Deletes a tag.

use indexmap::IndexMap;
use laravel::db;
use laravel::model::update;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::error::TicketsError;
use crate::models::{Ticket, TicketTag};
use crate::support::{actor, locks, tagging};

/// Deletes a tag (the PHP `DeleteTagAction`): every live ticket loses it (an `untagged` entry
/// each), then the tag is trashed.
#[derive(Debug, Clone, Copy, Default)]
pub struct DeleteTag;

impl DeleteTag {
    /// Deletes the tag.
    ///
    /// # Errors
    ///
    /// A database error.
    pub async fn execute(&self, tag: TicketTag, by: Option<ModelRef>) -> Result<TicketTag, TicketsError> {
        let by = actor::resolve(by, false);
        locks::transaction(async move || {
            Box::pin(locks::advisory(locks::TAGS)).await?;
            // A subquery, not an id list: a tag may sit on more tickets than a statement binds.
            let keys = db::table(tagging::PIVOT)
                .filter(db::col("ticket_tag_id").eq(tag.id))
                .select(["ticket_id"]);
            let tickets = Ticket::query()
                .filter(Ticket::id.is_in(keys))
                .filter(Ticket::kept())
                .order_by(Ticket::id.asc())
                .get()
                .await?;
            for mut ticket in tickets {
                let remove = IndexMap::from([(tag.id, tag.clone())]);
                Box::pin(tagging::change(
                    &mut ticket,
                    IndexMap::new(),
                    remove,
                    by.as_ref(),
                    by.is_none(),
                ))
                .await?;
            }
            // What is left: the links of deleted tickets.
            db::table(tagging::PIVOT)
                .filter(db::col("ticket_tag_id").eq(tag.id))
                .delete()
                .await?;
            let mut tag = tag.clone();
            update!(tag {
                deleted_at: Some(crate::support::dates::now())
            })
            .await?;
            Ok(tag)
        })
        .await
    }
}
