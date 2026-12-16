//! Host fixtures with the PHP contract scenario's morph names (`User`, `Team`, `Project`), a
//! gate the tests fill, and the test application (media library, approvals, likes, reports,
//! comments, lifecycle and attributes around the tickets provider).

#![allow(
    dead_code,
    missing_docs,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unused_async_trait_impl
)]

use std::sync::{Arc, LazyLock, Mutex};

use approvals_for_rust_laravel::ApprovalsServiceProvider;
use attributes_for_rust_laravel::AttributesServiceProvider;
use comments_for_rust_laravel::{Comment, CommentsServiceProvider};
use laravel::foundation::ApplicationBuilder;
use laravel::model::{create, model};
use laravel::testing::prelude::*;
use lifecycle_for_rust_laravel::LifecycleServiceProvider;
use likes_for_rust_laravel::LikesServiceProvider;
use media_library_for_rust_laravel::MediaLibraryServiceProvider;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::database::SoftDeletable;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use reports_for_rust_laravel::ReportsServiceProvider;
use serde_json::Value;
use tickets_for_rust_laravel::notifications::{TicketNotification, TicketNotifier};
use tickets_for_rust_laravel::{
    Ticket, TicketAssignee, TicketParty, TicketProject, TicketsError, TicketsGate, TicketsServiceProvider,
};

laravel::db::migrations!(pub fn fixture_migrations = "tests/migrations");

pub const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[model(table = "users", morph = "User")]
#[derive(laravel::auth::Authenticatable)]
pub struct User {
    pub id: i64,
    #[auth(username)]
    pub name: Option<String>,
    pub email: Option<String>,
    pub is_agent: bool,
    #[serde(skip)]
    pub password: laravel::hash::PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<laravel::auth::RememberToken>,
    pub created_at: Option<laravel::time::Timestamp>,
    pub updated_at: Option<laravel::time::Timestamp>,
    pub deleted_at: Option<laravel::time::Timestamp>,
}

impl SoftDeletable for User {
    const DELETED_AT: Option<&'static str> = Some("deleted_at");
}

impl TicketParty for User {
    fn ticket_display_name(&self) -> Option<String> {
        self.name.clone()
    }

    fn ticket_mail_address(&self) -> Option<String> {
        self.email.clone()
    }
}

impl TicketAssignee for User {
    fn ticket_assignee_name(&self) -> String {
        self.name.clone().unwrap_or_default()
    }

    async fn is_eligible_ticket_assignee(&self, _ticket: &Ticket) -> laravel::Result<bool> {
        Ok(self.is_agent)
    }
}

#[model(table = "teams", morph = "Team")]
pub struct Team {
    pub id: i64,
    pub name: String,
    pub created_at: Option<laravel::time::Timestamp>,
    pub updated_at: Option<laravel::time::Timestamp>,
}

impl SoftDeletable for Team {}

impl TicketParty for Team {
    fn ticket_display_name(&self) -> Option<String> {
        Some(self.name.clone())
    }

    fn can_be_agent(&self) -> bool {
        false
    }
}

impl TicketAssignee for Team {
    fn ticket_assignee_name(&self) -> String {
        self.name.clone()
    }

    async fn ticket_notifiables(&self) -> laravel::Result<Vec<ModelRef>> {
        let ids: Vec<i64> = laravel::db::table("team_user")
            .filter(laravel::db::col("team_id").eq(self.id))
            .pluck::<i64>("user_id")
            .await?;
        Ok(ids.into_iter().map(|id| ModelRef::new("User", id)).collect())
    }

    async fn is_eligible_ticket_assignee(&self, _ticket: &Ticket) -> laravel::Result<bool> {
        Ok(true)
    }
}

#[model(table = "projects", morph = "Project")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub key: String,
    pub created_at: Option<laravel::time::Timestamp>,
    pub updated_at: Option<laravel::time::Timestamp>,
}

impl SoftDeletable for Project {}

impl TicketProject for Project {
    fn ticket_reference_prefix(&self) -> String {
        self.key.clone()
    }
}

/// The agent ability: a user flagged `is_agent`; `assign`, `merge` and `manage` too.
pub struct Gate;

#[async_trait]
impl TicketsGate for Gate {
    async fn allows(&self, _ability: &str, user: &ModelRef) -> bool {
        if user.kind != "User" {
            return false;
        }
        let Some(id) = tickets_for_rust_laravel::parties::int_key(&user.id) else {
            return false;
        };
        User::query()
            .find(id)
            .await
            .ok()
            .flatten()
            .is_some_and(|user| user.is_agent)
    }
}

/// Every notification delivered, in order.
pub type Sent = Vec<(TicketNotification, Vec<String>)>;

pub static SENT: LazyLock<Mutex<Sent>> = LazyLock::new(Mutex::default);

/// Records the notifications instead of sending them.
pub struct Recorder;

#[async_trait]
impl TicketNotifier for Recorder {
    async fn deliver(&self, notification: &TicketNotification, channels: &[String]) -> Result<(), TicketsError> {
        SENT.lock().unwrap().push((notification.clone(), channels.to_vec()));
        Ok(())
    }
}

pub fn on_sqlite() -> bool {
    std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite")
}

/// The database (in-memory SQLite unless the CI leg says otherwise), the `sync` queue, and `envs`.
pub fn environment(envs: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut all = vec![
        (
            "DB_CONNECTION".to_owned(),
            std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned()),
        ),
        (
            "DATABASE_URL".to_owned(),
            std::env::var("DATABASE_URL").unwrap_or_else(|_| "sqlite::memory:".to_owned()),
        ),
        ("QUEUE_CONNECTION".to_owned(), "sync".to_owned()),
    ];
    all.extend(envs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())));
    all
}

pub fn provider() -> TicketsServiceProvider {
    TicketsServiceProvider::new()
        .api::<User>()
        .requester::<User>("user")
        .assignable::<User>("user")
        .assignable::<Team>("team")
        .project::<Project>("project")
}

pub fn configure_with(envs: &[(&str, &str)]) -> ApplicationBuilder {
    bare(environment(envs)).refresh_database()
}

/// The suite's application without a per-test database transaction.
pub fn bare(envs: Vec<(String, String)>) -> ApplicationBuilder {
    bare_with(envs, provider())
}

/// [`bare`] around another tickets provider.
pub fn bare_with(envs: Vec<(String, String)>, tickets: TicketsServiceProvider) -> ApplicationBuilder {
    bare_parts(envs, tickets, true)
}

/// [`bare_with`], with or without the fixture's [`TicketsGate`].
pub fn bare_parts(envs: Vec<(String, String)>, tickets: TicketsServiceProvider, gate: bool) -> ApplicationBuilder {
    testing_for_rust_laravel::app::configure(
        DIR,
        MediaLibraryServiceProvider::default()
            .model::<Ticket>()
            .model::<Comment>(),
    )
    .with_providers(|providers| {
        providers.add(ApprovalsServiceProvider::new());
        providers.add(LikesServiceProvider);
        providers.add(ReportsServiceProvider::new().reportable::<Comment>());
        providers.add(CommentsServiceProvider);
        providers.add(LifecycleServiceProvider::new().subject::<Ticket>());
        providers.add(AttributesServiceProvider::new());
        providers.add(query_builder_for_rust_laravel::QueryBuilderServiceProvider);
        providers.add(tickets);
    })
    .with_auth(|auth, _| {
        auth.session::<laravel::model::Users<User>>();
    })
    .with_envs(envs)
    .with_migrations(fixture_migrations())
    .with_services(move |app| {
        if gate {
            app.instance_as(Arc::new(Gate) as Arc<dyn TicketsGate>);
        }
        app.instance_as(Arc::new(Recorder) as Arc<dyn TicketNotifier>);
    })
}

pub fn configure() -> ApplicationBuilder {
    configure_with(&[])
}

pub fn create() -> Application {
    configure().create()
}

pub fn r<M: laravel::model::Model<Key = i64>>(model: &M) -> ModelRef {
    ModelRef::new(M::META.morph, *M::META.key.get(model))
}

/// Soft-deletes `user`, as PHP's `$user->delete()` with `SoftDeletes`.
pub async fn trash(user: &User) -> laravel::Result<()> {
    laravel::db::table("users")
        .filter(laravel::db::col("id").eq(user.id))
        .update(laravel::db::values! { deleted_at: laravel::time::Timestamp::now() })
        .await?;
    Ok(())
}

pub async fn user(name: &str, agent: bool) -> laravel::Result<User> {
    create!(User {
        name: Some(name.to_owned()),
        email: Some(format!("{}@example.com", name.to_lowercase())),
        is_agent: agent,
        password: "",
    })
    .await
}

pub async fn team(name: &str, members: &[&User]) -> laravel::Result<Team> {
    let team = create!(Team { name: name.to_owned() }).await?;
    for member in members {
        laravel::db::table("team_user")
            .insert(
                laravel::db::Values::new()
                    .set("team_id", team.id)
                    .set("user_id", member.id),
            )
            .await?;
    }
    Ok(team)
}

pub async fn project(name: &str, key: &str) -> laravel::Result<Project> {
    create!(Project {
        name: name.to_owned(),
        key: key.to_owned(),
    })
    .await
}

/// JSON as PHP's `JSON_PRETTY_PRINT` writes it (four spaces), with the trailing newline.
pub fn php_json(value: &Value) -> String {
    let mut out = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut out, formatter);
    serde::Serialize::serialize(value, &mut serializer).unwrap();
    let mut text = String::from_utf8(out).unwrap();
    text.push('\n');
    text
}
