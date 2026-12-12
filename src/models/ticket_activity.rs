use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::Value;

use crate::enums::{ActivityType, ActivityVisibility};

/// One entry of a ticket's append-only activity timeline. The package never updates or deletes
/// an entry; its `updating` and `deleting` hooks refuse a host's attempt (`activity.append_only`).
#[model(hooks)]
pub struct TicketActivity {
    /// The key.
    pub id: i64,
    /// The ticket.
    pub ticket_id: crate::keys::TicketId,
    /// What happened.
    #[column("type")]
    pub kind: ActivityType,
    /// The actor's morph name.
    pub actor_type: Option<String>,
    /// The actor's key.
    pub actor_id: Option<crate::keys::HostKey>,
    /// Whether the system acted.
    #[default]
    pub is_system: bool,
    /// Who sees the entry.
    pub visibility: ActivityVisibility,
    /// The change's details.
    pub properties: Option<Value>,
    /// When it happened.
    pub occurred_at: Timestamp,
}

impl TicketActivity {
    /// The actor, if any.
    #[must_use]
    pub fn actor(&self) -> Option<ModelRef> {
        match (&self.actor_type, self.actor_id) {
            (Some(kind), Some(id)) => Some(ModelRef::new(kind.clone(), crate::keys::host_ref(&id))),
            _ => None,
        }
    }
}

impl laravel::model::Hooks for TicketActivity {
    // Async by trait; refusing needs no await.
    #[allow(clippy::unused_async_trait_impl)]
    async fn updating(&mut self, _changes: &laravel::model::Changes<Self>) -> laravel::Result<()> {
        Err(crate::error::TicketsError::ActivityAppendOnly.into())
    }

    #[allow(clippy::unused_async_trait_impl)]
    async fn deleting(&self) -> laravel::Result<()> {
        Err(crate::error::TicketsError::ActivityAppendOnly.into())
    }
}

/// Builds [`TicketActivity`] rows.
#[factory(TicketActivity)]
pub struct TicketActivityFactory;

impl TicketActivityFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TicketActivity> {
        create!(TicketActivity {
            ticket_id: crate::keys::placeholder_ticket(1),
            kind: ActivityType::Updated,
            visibility: ActivityVisibility::Public,
            occurred_at: crate::support::dates::now(),
        })
    }
}
