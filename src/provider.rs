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

// The steps of `database/migrations` (eleven, as the PHP twin's). The compile cache can't see
// the directory: adding a step changes this comment too.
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
#[derive(Clone, Default)]
pub struct TicketsServiceProvider {
    roles: Roles,
    api: Option<Mount>,
}

/// Mounts the JSON API for the host's user type.
type Mount = Arc<dyn Fn(&mut Registrar) + Send + Sync>;

impl std::fmt::Debug for TicketsServiceProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TicketsServiceProvider")
            .field("roles", &self.roles)
            .field("api", &self.api.is_some())
            .finish()
    }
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

    /// Uses `definition` as the ticket lifecycle (the PHP `tickets.lifecycle`) instead of the
    /// shipped [`TicketLifecycle`](crate::TicketLifecycle). The boot checks it
    /// ([`validate_lifecycle`](crate::validate_lifecycle)).
    ///
    /// The lifecycle is one per process, like the model registrations: it takes effect here,
    /// before the application is built, because the lifecycle package reads the `status`
    /// lifecycle when it registers [`Ticket`](crate::Ticket).
    #[must_use]
    pub fn lifecycle(self, definition: impl crate::TicketLifecycleDefinition) -> Self {
        crate::lifecycle::install(Arc::new(definition));
        self
    }

    /// Serves the JSON API (with `TICKETS_ROUTES=on`) to users of type `U`, signed in through the
    /// session guard: the routes run in the `web` group under `TICKETS_ROUTES_PREFIX`.
    #[must_use]
    pub fn api<U: crate::http::ApiUser>(mut self) -> Self {
        self.api = Some(Arc::new(crate::http::register::<U>));
        self
    }

    /// Serves the JSON API (with `TICKETS_ROUTES=on`) to users the request guard `G` finds
    /// (API tokens), stateless.
    #[must_use]
    pub fn api_via<U: crate::http::ApiUser, G: laravel::auth::RequestGuard<User = U>>(mut self) -> Self {
        self.api = Some(Arc::new(crate::http::register_via::<U, G>));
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
        if let Some(mount) = &self.api
            && app.config().section::<TicketsConfig>().routes.0
        {
            mount(app);
        }
    }

    // Boot only validates.
    async fn boot(&self, app: &Container) -> laravel::Result<()> {
        let settings = app.config().section::<TicketsConfig>().clone();
        crate::validate_lifecycle(&*crate::lifecycle::definition())
            .map_err(crate::TicketsError::InvalidConfiguration)?;
        settings.validate().map_err(crate::TicketsError::InvalidConfiguration)?;
        let comments = app
            .config()
            .get::<comments_for_rust_laravel::CommentsConfig>()
            .is_some();
        settings
            .validate_key_alignment(comments)
            .map_err(crate::TicketsError::InvalidConfiguration)?;
        // Against the host's priorities when it binds its own, not the shipped ones.
        settings
            .default_priority_checked(&crate::priorities::Priorities::current().await)
            .map_err(crate::TicketsError::InvalidConfiguration)?;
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
