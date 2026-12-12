use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;

/// Someone watching a ticket: told about its changes. `auto` marks a watch the package
/// started on its own (requester, assignee, agent replier, mention).
#[model]
pub struct TicketWatcher {
    /// The key.
    pub id: i64,
    /// The ticket.
    pub ticket_id: crate::keys::TicketId,
    /// The watcher's morph name.
    pub watcher_type: String,
    /// The watcher's key.
    pub watcher_id: crate::keys::HostKey,
    /// Whether the package started the watch.
    #[default]
    pub auto: bool,
    /// When.
    pub created_at: Option<Timestamp>,
}

impl TicketWatcher {
    /// The watcher.
    #[must_use]
    pub fn watcher(&self) -> ModelRef {
        ModelRef::new(self.watcher_type.clone(), crate::keys::host_ref(&self.watcher_id))
    }
}

/// Builds [`TicketWatcher`] rows.
#[factory(TicketWatcher)]
pub struct TicketWatcherFactory;

impl TicketWatcherFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<TicketWatcher> {
        create!(TicketWatcher {
            ticket_id: crate::keys::placeholder_ticket(1),
            watcher_type: "user",
            watcher_id: crate::keys::placeholder_host(fake),
        })
    }
}
