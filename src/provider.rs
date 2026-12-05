//! The service provider: configuration, migrations, translations, listeners, commands, the
//! schedule and the JSON API.

use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Container, Registrar};
use laravel::embed::Embedded;
use laravel::foundation::ServiceProvider;
use package_toolkit_for_rust_laravel::{reference, translation};

use crate::NAMESPACE;
use crate::config::TicketsConfig;
use crate::contract::TicketsApi;
use crate::listeners;
use crate::manager::TicketsManager;
use crate::parties::{Roles, TicketAssignee, TicketParty, TicketProject};

static LANG: Embedded = laravel::embed!("resources/lang");

laravel::db::migrations!(fn migrations = "database/migrations");

/// Registers tickets. Name the host models in their roles:
///
/// ```ignore
/// TicketsServiceProvider::new()
///     .requester::<User>("user")
///     .assignable::<User>("user")
///     .project::<Project>("project")
/// ```
///
/// Register the ticket with the lifecycle and media-library providers too:
/// `LifecycleServiceProvider::new().subject::<Ticket>()` and
/// `MediaLibraryServiceProvider::default().model::<Ticket>()`.
#[derive(Debug, Clone, Default)]
pub struct TicketsServiceProvider {
    roles: Roles,
}

impl TicketsServiceProvider {
    /// A provider with no host models yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// `M` may request tickets, as `alias` (the PHP `tickets.requesters`).
    #[must_use]
    pub fn requester<M: TicketParty>(mut self, alias: &str) -> Self {
        self.roles.requester::<M>(alias);
        self
    }

    /// Tickets may be assigned to `M`, as `alias` (the PHP `tickets.assignables`).
    #[must_use]
    pub fn assignable<M: TicketAssignee>(mut self, alias: &str) -> Self {
        self.roles.assignable::<M>(alias);
        self
    }

    /// `M` may watch tickets, as `alias` (the PHP `tickets.watchables`; by default requesters and
    /// assignables may).
    #[must_use]
    pub fn watchable<M: TicketParty>(mut self, alias: &str) -> Self {
        self.roles.watchable::<M>(alias);
        self
    }

    /// `M` groups tickets, as `alias` (the PHP `tickets.projects`).
    #[must_use]
    pub fn project<M: TicketProject>(mut self, alias: &str) -> Self {
        self.roles.project::<M>(alias);
        self
    }
}

impl ServiceProvider for TicketsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        package_toolkit_for_rust_laravel::configure(config, env);
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        translation::register(NAMESPACE, &LANG);
        reference::register_default(app);
        self.roles.install();
        if app.config().section::<TicketsConfig>().run_migrations {
            app.migrations().add(migrations());
        }
        app.instance_as(Arc::new(TicketsManager) as Arc<dyn TicketsApi>);
        app.discover(env!("CARGO_CRATE_NAME"));
        // Lifecycle → tickets, inside the transition's transaction; comments → tickets.
        app.events()
            .listen_at_dispatch(listeners::transitioning)
            .listen_at_dispatch(listeners::transitioned)
            .listen_at_dispatch(listeners::comment_mentioned);
        // Tickets → notifications, each after its change commits.
        app.events()
            .listen(listeners::created)
            .listen(listeners::assigned)
            .listen(listeners::replied)
            .listen(listeners::note_added)
            .listen(listeners::mention_notice)
            .listen(listeners::resolved)
            .listen(listeners::closed)
            .listen(listeners::reopened)
            .listen(listeners::overdue)
            .listen(listeners::due_soon)
            .listen(listeners::merged);
        crate::http::routes(app);
    }

    // Boot only validates; the trait makes it async.
    #[allow(clippy::unused_async_trait_impl)]
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let settings = app.config().section::<TicketsConfig>().clone();
        settings.validate().map_err(crate::TicketsError::InvalidConfiguration)?;
        if let Some((kind, alias)) = self.roles.invalid_aliases().into_iter().next() {
            return Err(crate::TicketsError::InvalidConfiguration(
                package_toolkit_for_rust_laravel::config::ConfigError::invalid(
                    format!("tickets.{kind}"),
                    alias,
                    "a map of snake_case alias => model",
                ),
            )
            .into());
        }
        Ok(())
    }
}
