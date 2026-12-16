//! Forgets field values no definition covers.

use attributes_for_rust_laravel::Attribute;
use laravel::model::Model;

use crate::error::TicketsError;
use crate::models::Ticket;
use crate::support::fields;

/// Forgets (purges) the values of keys no live field of a ticket's scope defines (the PHP
/// `PruneOrphanFieldValuesAction`); returns how many went (or would, with `dry_run`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PruneOrphanFieldValues;

impl PruneOrphanFieldValues {
    /// Prunes in chunks of `chunk` tickets.
    ///
    /// # Errors
    ///
    /// A database error, or [`TicketsError::InvalidConfiguration`] when a page doesn't move past
    /// the walk's cursor (upper-case ULIDs an earlier build left: ULID keys must be stored lower case).
    pub async fn execute(&self, dry_run: bool, chunk: u64) -> Result<u64, TicketsError> {
        let chunk = chunk.max(1);
        let mut pruned = 0;
        let mut after: Option<crate::keys::TicketId> = None;
        loop {
            let owners = laravel::db::table(<Attribute as Model>::META.table)
                .select(["owner_id"])
                .filter(laravel::db::col("owner_type").eq(<Ticket as Model>::META.morph))
                .filter(laravel::db::col("deleted_at").is_null());
            let mut query = Ticket::query().filter(Ticket::id.is_in(owners));
            if let Some(after) = after {
                query = query.filter(Ticket::id.gt(after));
            }
            let tickets = query.order_by(Ticket::id.asc()).limit(chunk).get().await?;
            let Some(last) = tickets.last() else {
                break;
            };
            crate::keys::advanced("tickets", after.as_ref(), tickets.iter().map(|ticket| &ticket.id))?;
            after = Some(last.id);
            for ticket in &tickets {
                pruned += Box::pin(prune(ticket, dry_run)).await?;
            }
        }
        Ok(pruned)
    }
}

async fn prune(ticket: &Ticket, dry_run: bool) -> Result<u64, TicketsError> {
    let known = Box::pin(fields::known_keys(ticket)).await?;
    let names: Vec<String> = Attribute::query()
        .filter(Attribute::owner_type.eq(<Ticket as Model>::META.morph.to_owned()))
        .filter(Attribute::owner_id.eq(ticket.id))
        .filter(Attribute::deleted_at.is_null())
        .pluck(Attribute::name)
        .await?;
    let orphans: Vec<String> = names.into_iter().filter(|name| !known.contains(name)).collect();
    if !dry_run && !orphans.is_empty() {
        attributes_for_rust_laravel::OwnerAttributes::resolve(attributes_for_rust_laravel::Owner::new(ticket))
            .await?
            .forget_with(orphans.clone(), true)
            .await?;
    }
    Ok(orphans.len() as u64)
}
