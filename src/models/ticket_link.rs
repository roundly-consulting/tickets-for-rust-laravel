use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

use crate::enums::LinkType;

/// A link from one ticket to another. A symmetric `relates_to` link is stored once per
/// direction.
#[model]
pub struct TicketLink {
    /// The key.
    pub id: i64,
    /// The ticket the link starts at.
    pub ticket_id: crate::keys::TicketId,
    /// The ticket it points at.
    pub related_ticket_id: crate::keys::TicketId,
    /// How they relate.
    #[column("type")]
    pub kind: LinkType,
    /// Who linked them: morph name.
    pub created_by_type: Option<String>,
    /// Who linked them: key.
    pub created_by_id: Option<crate::keys::HostKey>,
    /// When.
    pub created_at: Option<Timestamp>,
}

impl TicketLink {
    /// Who linked the tickets.
    #[must_use]
    pub fn created_by(&self) -> Option<ModelRef> {
        match (&self.created_by_type, self.created_by_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::host_ref(&id))),
            _ => None,
        }
    }
}

/// Builds [`TicketLink`] rows.
#[factory(TicketLink)]
pub struct TicketLinkFactory;

impl TicketLinkFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TicketLink> {
        create!(TicketLink {
            ticket_id: crate::keys::placeholder_ticket(1),
            related_ticket_id: crate::keys::placeholder_ticket(2),
            kind: LinkType::RelatesTo,
        })
    }
}
