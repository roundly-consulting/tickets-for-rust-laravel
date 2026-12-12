//! The package's settings, read from the `TICKETS_*` environment as the PHP twin's
//! `config/tickets.php` reads it. Lists the PHP config holds as arrays read comma-separated
//! variables here (`TICKETS_CHANNELS=web,email`); the guest fields are set in code with
//! `config.section_mut::<TicketsConfig>()`.

#![allow(clippy::struct_excessive_bools)]

use std::fmt;
use std::future::Future;
use std::str::FromStr;

use laravel::config::Section;
use laravel::context::Context;
use package_toolkit_for_rust_laravel::config::ConfigError;

use crate::enums::{NotificationType, StatusCategory};
use crate::support::durations::Duration;

tokio::task_local! {
    static SCOPED: TicketsConfig;
}

/// An on/off switch: `true`/`1`/`yes`/`on` or `false`/`0`/`no`/`off` (blank is off), as the
/// PHP twin's `env('…', 'on')` switches read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flag(pub bool);

impl FromStr for Flag {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => Ok(Self(true)),
            "" | "0" | "false" | "no" | "off" => Ok(Self(false)),
            other => Err(format!(
                "expected a boolean (true/false, 1/0, yes/no, on/off), got [{other}]"
            )),
        }
    }
}

impl From<bool> for Flag {
    fn from(value: bool) -> Self {
        Self(value)
    }
}

impl fmt::Display for Flag {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(if self.0 { "on" } else { "off" })
    }
}

/// The type a guest field's values are stored as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestFieldType {
    /// Text.
    String,
    /// A whole number.
    Integer,
    /// A number.
    Float,
    /// A boolean.
    Boolean,
}

/// How a guest field's value is cleaned before it is stored or matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Normalize {
    /// Trimmed and lower-cased.
    Email,
    /// Trimmed, spaces, dashes, dots and brackets removed.
    Phone,
}

/// One field a guest is described by (`tickets.guests.fields.<name>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestField {
    /// The field name (`email`).
    pub name: String,
    /// The stored type.
    pub kind: GuestFieldType,
    /// Laravel-style rules: `required`, `nullable`, `string`, `email`, `max:N`, `min:N`.
    pub rules: Vec<String>,
    /// Whether it is the guest's display name (exactly one field is).
    pub display: bool,
    /// Whether it finds a returning guest (unique among guests, never encrypted).
    pub identifying: bool,
    /// The notification channel the value addresses (`mail`).
    pub route: Option<String>,
    /// Whether the value is stored encrypted.
    pub encrypted: bool,
    /// How the value is cleaned.
    pub normalize: Option<Normalize>,
}

impl GuestField {
    /// A field `name` of `kind`, with no rules or roles.
    pub fn new(name: impl Into<String>, kind: GuestFieldType) -> Self {
        Self {
            name: name.into(),
            kind,
            rules: Vec::new(),
            display: false,
            identifying: false,
            route: None,
            encrypted: false,
            normalize: None,
        }
    }

    /// With validation rules.
    #[must_use]
    pub fn rules<S: Into<String>>(mut self, rules: impl IntoIterator<Item = S>) -> Self {
        self.rules = rules.into_iter().map(Into::into).collect();
        self
    }

    /// As the display name.
    #[must_use]
    pub const fn display(mut self) -> Self {
        self.display = true;
        self
    }

    /// As an identifying field.
    #[must_use]
    pub const fn identifying(mut self) -> Self {
        self.identifying = true;
        self
    }

    /// Addressing the notification channel `route`.
    #[must_use]
    pub fn route(mut self, route: impl Into<String>) -> Self {
        self.route = Some(route.into());
        self
    }

    /// Stored encrypted.
    #[must_use]
    pub const fn encrypted(mut self) -> Self {
        self.encrypted = true;
        self
    }

    /// Cleaned with `normalize`.
    #[must_use]
    pub const fn normalize(mut self, normalize: Normalize) -> Self {
        self.normalize = Some(normalize);
        self
    }

    /// `value` as this field stores and matches it: trimmed (blank is no value), then cleaned.
    #[must_use]
    pub fn normalise(&self, value: &serde_json::Value) -> serde_json::Value {
        let serde_json::Value::String(text) = value else {
            return value.clone();
        };
        let text = text.trim();
        if text.is_empty() {
            return serde_json::Value::Null;
        }
        serde_json::Value::String(match self.normalize {
            Some(Normalize::Email) => text.to_lowercase(),
            Some(Normalize::Phone) => text
                .chars()
                .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '.' | '(' | ')'))
                .collect(),
            None => text.to_owned(),
        })
    }
}

/// The shipped guest fields: a display `name`, an identifying `email` (mail) and `phone` (SMS).
#[must_use]
pub(crate) fn default_guest_fields() -> Vec<GuestField> {
    vec![
        GuestField::new("name", GuestFieldType::String)
            .rules(["required", "string", "max:120"])
            .display(),
        GuestField::new("email", GuestFieldType::String)
            .rules(["nullable", "email:rfc", "max:191"])
            .identifying()
            .route("mail")
            .normalize(Normalize::Email),
        GuestField::new("phone", GuestFieldType::String)
            .rules(["nullable", "string", "max:32"])
            .identifying()
            .route("vonage")
            .normalize(Normalize::Phone),
    ]
}

/// The shipped attachment mime types.
pub const DEFAULT_ATTACHMENT_MIMES: [&str; 12] = [
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
    "application/pdf",
    "text/plain",
    "text/csv",
    "application/zip",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
];

const SHIPPED_CHANNELS: [&str; 5] = ["web", "email", "api", "phone", "chat"];

/// The package's settings.
#[derive(Clone, Debug, Section)]
pub struct TicketsConfig {
    /// Run the package migrations (`TICKETS_RUN_MIGRATIONS`); off when the host copies them.
    #[env("TICKETS_RUN_MIGRATIONS", default = true)]
    pub run_migrations: bool,

    /// The key type of tickets and guests (`TICKETS_PRIMARY_KEY_TYPE`): `bigint`, `uuid` or `ulid`.
    /// It must be the type this build stores ([`primary_key_type`](crate::primary_key_type)):
    /// `uuid` and `ulid` need the `uuid-ids` / `ulid-ids` feature.
    #[env("TICKETS_PRIMARY_KEY_TYPE", default = "bigint")]
    pub primary_key_type: String,

    /// The key type of the host models tickets point at (`TICKETS_KEY_TYPE`): `bigint`, `uuid` or
    /// `ulid`. It must be the type this build stores ([`host_key_type`](crate::host_key_type)):
    /// `uuid` and `ulid` need the `uuid-keys` / `ulid-keys` feature.
    #[env("TICKETS_KEY_TYPE", default = "bigint")]
    pub key_type: String,

    /// How long a resolved ticket waits before it closes: an ISO-8601 duration or `off`
    /// (`TICKETS_AUTO_CLOSE_AFTER`).
    #[env("TICKETS_AUTO_CLOSE_AFTER", default = "P7D")]
    pub auto_close_after: String,

    /// The priority of a ticket created without one (`TICKETS_DEFAULT_PRIORITY`).
    #[env("TICKETS_DEFAULT_PRIORITY", default = "normal")]
    pub default_priority: String,

    /// The reference prefix of tickets outside a project (`TICKETS_REFERENCE_PREFIX`).
    #[env("TICKETS_REFERENCE_PREFIX", default = "TCK")]
    pub reference_prefix: String,

    /// The intake channels (`TICKETS_CHANNELS`, comma-separated).
    #[env("TICKETS_CHANNELS", separator = ",", default = SHIPPED_CHANNELS.iter().map(|c| (*c).to_owned()).collect())]
    pub channels: Vec<String>,

    /// The channel of a ticket created without one (`TICKETS_DEFAULT_CHANNEL`).
    #[env("TICKETS_DEFAULT_CHANNEL", default = "api")]
    pub default_channel: String,

    /// The window before the due date in which the sweep flags a ticket as due soon: a
    /// duration or `off` (`TICKETS_DUE_SOON_WINDOW`).
    #[env("TICKETS_DUE_SOON_WINDOW", default = "PT4H")]
    pub due_soon_window: String,

    /// The unresolved status categories the due sweep leaves alone (`TICKETS_DUE_SKIP_CATEGORIES`).
    #[env("TICKETS_DUE_SKIP_CATEGORIES", separator = ",", default = Vec::new())]
    pub due_skip_categories: Vec<String>,

    /// The application's zone durations are added in (`APP_TIMEZONE`, the PHP `app.timezone`):
    /// Laravel Rust keeps none. A calendar day is 23 or 25 hours across a DST change there.
    #[env("APP_TIMEZONE", default = "UTC")]
    pub app_timezone: String,

    /// Serve the guest endpoints and accept guest requesters (`TICKETS_GUESTS`).
    #[env("TICKETS_GUESTS", default = Flag(true))]
    pub guests: Flag,

    /// The guest fields.
    #[section(default = default_guest_fields())]
    pub guest_fields: Vec<GuestField>,

    /// A guest must give at least one identifying field (`TICKETS_GUESTS_REQUIRE_ONE_IDENTIFYING`).
    #[env("TICKETS_GUESTS_REQUIRE_ONE_IDENTIFYING", default = Flag(true))]
    pub guests_require_one_identifying: Flag,

    /// A returning guest's other fields are updated from the new input
    /// (`TICKETS_GUESTS_UPDATE_ON_RESOLVE`).
    #[env("TICKETS_GUESTS_UPDATE_ON_RESOLVE", default = Flag(false))]
    pub guests_update_on_resolve: Flag,

    /// How long a guest link stays valid (`TICKETS_GUEST_LINK_TTL`).
    #[env("TICKETS_GUEST_LINK_TTL", default = "P30D")]
    pub guest_link_ttl: String,

    /// Revoke every guest link when the ticket closes (`TICKETS_GUESTS_REVOKE_ON_CLOSE`).
    #[env("TICKETS_GUESTS_REVOKE_ON_CLOSE", default = Flag(false))]
    pub guests_revoke_on_close: Flag,

    /// How deep the category tree may go (`TICKETS_CATEGORIES_MAX_DEPTH`, 1–50).
    #[env("TICKETS_CATEGORIES_MAX_DEPTH", default = "5")]
    pub categories_max_depth: String,

    /// The validation rules a custom field may carry (`TICKETS_FIELDS_ALLOWED_RULES`).
    #[env("TICKETS_FIELDS_ALLOWED_RULES", separator = ",", default = vec![
        "min".to_owned(), "max".to_owned(), "between".to_owned(), "regex".to_owned(), "digits".to_owned(),
        "digits_between".to_owned(), "alpha".to_owned(), "alpha_num".to_owned(), "alpha_dash".to_owned(),
        "starts_with".to_owned(), "ends_with".to_owned(),
    ])]
    pub fields_allowed_rules: Vec<String>,

    /// The states in which required custom fields may stay empty
    /// (`TICKETS_FIELDS_DEFER_REQUIRED_IN`).
    #[env("TICKETS_FIELDS_DEFER_REQUIRED_IN", separator = ",", default = Vec::new())]
    pub fields_defer_required_in: Vec<String>,

    /// Approve a ticket reply the comments moderation left pending (`TICKETS_COMMENTS_AUTO_APPROVE`).
    #[env("TICKETS_COMMENTS_AUTO_APPROVE", default = Flag(true))]
    pub comments_auto_approve: Flag,

    /// A requester's reply reopens a resolved ticket (`TICKETS_REPLY_REOPENS`).
    #[env("TICKETS_REPLY_REOPENS", default = Flag(true))]
    pub reply_reopens: Flag,

    /// Watchers may view the ticket (`TICKETS_WATCHERS_CAN_VIEW`).
    #[env("TICKETS_WATCHERS_CAN_VIEW", default = Flag(true))]
    pub watchers_can_view: Flag,

    /// The requester watches a new ticket (`TICKETS_AUTO_WATCH_REQUESTER`).
    #[env("TICKETS_AUTO_WATCH_REQUESTER", default = Flag(true))]
    pub auto_watch_requester: Flag,

    /// The assignee watches the ticket (`TICKETS_AUTO_WATCH_ASSIGNEE`).
    #[env("TICKETS_AUTO_WATCH_ASSIGNEE", default = Flag(true))]
    pub auto_watch_assignee: Flag,

    /// An agent who writes on the ticket watches it (`TICKETS_AUTO_WATCH_AGENT_REPLIERS`).
    #[env("TICKETS_AUTO_WATCH_AGENT_REPLIERS", default = Flag(true))]
    pub auto_watch_agent_repliers: Flag,

    /// Someone mentioned who may read the comment watches it (`TICKETS_AUTO_WATCH_MENTIONED`).
    #[env("TICKETS_AUTO_WATCH_MENTIONED", default = Flag(false))]
    pub auto_watch_mentioned: Flag,

    /// The ability that makes a user an agent (`TICKETS_ABILITY_AGENT`).
    #[env("TICKETS_ABILITY_AGENT", default = "tickets.agent")]
    pub ability_agent: String,

    /// The ability to assign others (`TICKETS_ABILITY_ASSIGN`).
    #[env("TICKETS_ABILITY_ASSIGN", default = "tickets.assign")]
    pub ability_assign: String,

    /// The ability to merge tickets (`TICKETS_ABILITY_MERGE`).
    #[env("TICKETS_ABILITY_MERGE", default = "tickets.agent")]
    pub ability_merge: String,

    /// The ability to delete tickets and run categories, fields and tags (`TICKETS_ABILITY_MANAGE`).
    #[env("TICKETS_ABILITY_MANAGE", default = "tickets.manage")]
    pub ability_manage: String,

    /// The transitions a requester may run on their own ticket (`TICKETS_REQUESTER_TRANSITIONS`).
    #[env("TICKETS_REQUESTER_TRANSITIONS", separator = ",", default = vec!["close".to_owned(), "reopen".to_owned()])]
    pub requester_transitions: Vec<String>,

    /// Watchers may run the requester transitions too (`TICKETS_PARTICIPANTS_CAN_TRANSITION`).
    #[env("TICKETS_PARTICIPANTS_CAN_TRANSITION", default = Flag(false))]
    pub participants_can_transition: Flag,

    /// Anyone signed in may file a ticket (`TICKETS_SELF_SERVICE`).
    #[env("TICKETS_SELF_SERVICE", default = Flag(true))]
    pub self_service: Flag,

    /// The requester may edit an unresolved ticket's subject and description
    /// (`TICKETS_REQUESTER_CAN_EDIT`).
    #[env("TICKETS_REQUESTER_CAN_EDIT", default = Flag(true))]
    pub requester_can_edit: Flag,

    /// Unknown tag names are created on the fly (`TICKETS_TAGS_FREE_FORM`).
    #[env("TICKETS_TAGS_FREE_FORM", default = Flag(true))]
    pub tags_free_form: Flag,

    /// Links between tickets of different projects (`TICKETS_LINKS_CROSS_PROJECT`).
    #[env("TICKETS_LINKS_CROSS_PROJECT", default = Flag(true))]
    pub links_cross_project: Flag,

    /// How deep the cycle check follows links (`TICKETS_LINKS_MAX_DEPTH`, 1–1000).
    #[env("TICKETS_LINKS_MAX_DEPTH", default = "50")]
    pub links_max_depth: String,

    /// Unresolved blockers prevent starting a ticket (`TICKETS_LINKS_BLOCKERS_PREVENT_START`).
    #[env("TICKETS_LINKS_BLOCKERS_PREVENT_START", default = Flag(false))]
    pub links_blockers_prevent_start: Flag,

    /// Merging across projects (`TICKETS_MERGE_CROSS_PROJECT`).
    #[env("TICKETS_MERGE_CROSS_PROJECT", default = Flag(false))]
    pub merge_cross_project: Flag,

    /// A merge moves the source's attachments (`TICKETS_MERGE_MOVE_ATTACHMENTS`).
    #[env("TICKETS_MERGE_MOVE_ATTACHMENTS", default = Flag(true))]
    pub merge_move_attachments: Flag,

    /// The media bucket of ticket attachments (`TICKETS_ATTACHMENTS_BUCKET`).
    #[env("TICKETS_ATTACHMENTS_BUCKET", default = "attachments")]
    pub attachments_bucket: String,

    /// The (private) disk of ticket attachments (`TICKETS_ATTACHMENTS_DISK`).
    #[env("TICKETS_ATTACHMENTS_DISK", default = "local")]
    pub attachments_disk: String,

    /// The accepted mime types; `none` accepts any (`TICKETS_ATTACHMENTS_MIMES`).
    #[env("TICKETS_ATTACHMENTS_MIMES", separator = ",", default = DEFAULT_ATTACHMENT_MIMES.iter().map(|m| (*m).to_owned()).collect())]
    pub attachments_mimes: Vec<String>,

    /// The size cap in kilobytes (`TICKETS_ATTACHMENTS_MAX_KB`).
    #[env("TICKETS_ATTACHMENTS_MAX_KB", default = "10240")]
    pub attachments_max_kb: String,

    /// Record the activity timeline (`TICKETS_ACTIVITY`).
    #[env("TICKETS_ACTIVITY", default = Flag(true))]
    pub activity: Flag,

    /// Attribute a call without an actor to the request's authenticated user (the
    /// [`ActorFromAuth`](crate::ActorFromAuth) middleware) or the user [`acting_as`](crate::acting_as)
    /// scoped (`TICKETS_ACTOR_FROM_AUTH`). The package's API passes its user explicitly.
    #[env("TICKETS_ACTOR_FROM_AUTH", default = Flag(true))]
    pub actor_from_auth: Flag,

    /// Serve the JSON API (`TICKETS_ROUTES`).
    #[env("TICKETS_ROUTES", default = Flag(false))]
    pub routes: Flag,

    /// The URI prefix of the API (`TICKETS_ROUTES_PREFIX`).
    #[env("TICKETS_ROUTES_PREFIX", default = "api")]
    pub routes_prefix: String,

    /// The largest page a list returns (`TICKETS_ROUTES_MAX_PER_PAGE`, 1–1000).
    #[env("TICKETS_ROUTES_MAX_PER_PAGE", default = "100")]
    pub routes_max_per_page: String,

    /// Requests a minute per user (`TICKETS_ROUTES_RATE_LIMIT`).
    #[env("TICKETS_ROUTES_RATE_LIMIT", default = "120")]
    pub routes_rate_limit: String,

    /// Guest requests a minute per IP and ticket (`TICKETS_ROUTES_GUEST_RATE_LIMIT`).
    #[env("TICKETS_ROUTES_GUEST_RATE_LIMIT", default = "30")]
    pub routes_guest_rate_limit: String,

    /// The most tickets a bulk call takes (`TICKETS_ROUTES_BULK_MAX`, 1–1000).
    #[env("TICKETS_ROUTES_BULK_MAX", default = "100")]
    pub routes_bulk_max: String,

    /// Send notifications (`TICKETS_NOTIFICATIONS`).
    #[env("TICKETS_NOTIFICATIONS", default = Flag(true))]
    pub notifications: Flag,

    /// The channels notifications go out on (`TICKETS_NOTIFICATIONS_CHANNELS`).
    #[env("TICKETS_NOTIFICATIONS_CHANNELS", separator = ",", default = vec!["mail".to_owned()])]
    pub notifications_channels: Vec<String>,

    /// The queue notifications go on; blank is the default (`TICKETS_NOTIFICATIONS_QUEUE`).
    #[env("TICKETS_NOTIFICATIONS_QUEUE", default = "")]
    pub notifications_queue: String,

    /// Tell the one who acted too (`TICKETS_NOTIFY_ACTOR`).
    #[env("TICKETS_NOTIFY_ACTOR", default = Flag(false))]
    pub notify_actor: Flag,

    /// Mail guest requesters and guest watchers (`TICKETS_NOTIFY_GUESTS`).
    #[env("TICKETS_NOTIFY_GUESTS", default = Flag(true))]
    pub notify_guests: Flag,

    /// The link a signed-in recipient's mail opens, `{reference}` filled in
    /// (`TICKETS_NOTIFICATIONS_URL`); blank is no button.
    #[env("TICKETS_NOTIFICATIONS_URL", default = "")]
    pub notifications_url: String,

    /// The notification types switched off (`TICKETS_NOTIFICATIONS_OFF`, comma-separated:
    /// `due_soon,mentioned`): the PHP twin's `types.<type> => false`.
    #[env("TICKETS_NOTIFICATIONS_OFF", separator = ",", default = Vec::new())]
    pub notifications_off: Vec<String>,
}

const PREFIX_FIRST: fn(char) -> bool = |c| c.is_ascii_uppercase();

/// Whether `prefix` is a valid reference prefix: an upper-case letter and up to nine upper-case
/// letters or digits.
#[must_use]
pub fn is_reference_prefix(prefix: &str) -> bool {
    let mut chars = prefix.chars();
    chars.next().is_some_and(PREFIX_FIRST)
        && prefix.len() <= 10
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn snake(name: &str, max: usize) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && name.len() <= max
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `value` (blank: `bigint`) is a key type, and the one this build stores.
fn compiled_key_type(key: &str, value: &str, compiled: &str, features: &str) -> Result<(), ConfigError> {
    let given = value.trim();
    let given = if given.is_empty() {
        "bigint".to_owned()
    } else {
        given.to_ascii_lowercase()
    };
    if !["bigint", "uuid", "ulid"].contains(&given.as_str()) {
        return Err(invalid(key, value, "one of: bigint, uuid, ulid"));
    }
    if given != compiled {
        return Err(invalid(
            key,
            value,
            &format!("{compiled}, the type this build stores (enable the `{features}` feature for another)"),
        ));
    }
    Ok(())
}

fn invalid(key: &str, value: impl fmt::Display, expected: &str) -> ConfigError {
    ConfigError::invalid(format!("tickets.{key}"), value, expected)
}

fn ranged(key: &str, raw: &str, min: i64, max: i64) -> Result<i64, ConfigError> {
    raw.trim()
        .parse::<i64>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| invalid(key, raw, &format!("a whole number from {min} to {max}")))
}

impl TicketsConfig {
    /// The settings in force: a [`scope`](Self::scope)d override, else the application's.
    #[must_use]
    pub fn current() -> Self {
        if let Ok(scoped) = SCOPED.try_with(Clone::clone) {
            return scoped;
        }
        Context::current()
            .and_then(|_| laravel::config().get::<Self>().cloned())
            .unwrap_or_default()
    }

    /// Runs `work` with `self` as the settings, as PHP's `config()->set('tickets.…')` does for
    /// the rest of a request. Only `work` (and what it awaits in place) sees them: a queued job
    /// reads the application's settings.
    pub async fn scope<F: Future>(self, work: F) -> F::Output {
        SCOPED.scope(self, work).await
    }

    /// The two key types agree wherever one column holds both (the PHP `KeyAlignment`):
    /// `comments.key_type` keys both a comment's subject (a ticket, `tickets.primary_key_type`)
    /// and its author (a user, `tickets.key_type`), and a guest (keyed like a ticket) is stored as
    /// a requester and a watcher (host columns). So a build whose `*-keys` and `*-ids` features
    /// name different types refuses the comments provider (`comments`: it is registered) and
    /// guests (`TICKETS_GUESTS`).
    ///
    /// # Errors
    ///
    /// A conflict naming the keys when the types differ and comments or guests are in use.
    pub fn validate_key_alignment(&self, comments: bool) -> Result<(), ConfigError> {
        let (host, primary) = (crate::keys::host_key_type(), crate::keys::primary_key_type());
        if host == primary {
            return Ok(());
        }
        if comments {
            return Err(ConfigError::conflict(format!(
                "tickets.key_type ({host}) and tickets.primary_key_type ({primary}) must be one type while the comments provider is registered: comments.key_type ({primary}) keys both a comment's subject (the ticket) and its author (a user). Enable matching `*-keys` and `*-ids` features."
            )));
        }
        if self.guests.0 {
            return Err(ConfigError::conflict(format!(
                "tickets.key_type ({host}) and tickets.primary_key_type ({primary}) must be one type while guests are on (TICKETS_GUESTS): a guest, keyed by tickets.primary_key_type, is stored as a requester and a watcher, keyed by tickets.key_type. Turn guests off or enable matching `*-keys` and `*-ids` features."
            )));
        }
        Ok(())
    }

    /// Checks every setting, as the PHP twin's strict readers do (the default priority is checked
    /// against the bound priorities at boot, see [`Self::default_priority_checked`]).
    ///
    /// # Errors
    ///
    /// The first invalid setting, with the PHP twin's key and expectation.
    pub fn validate(&self) -> Result<(), ConfigError> {
        compiled_key_type(
            "primary_key_type",
            &self.primary_key_type,
            crate::keys::primary_key_type(),
            "uuid-ids` or `ulid-ids",
        )?;
        compiled_key_type(
            "key_type",
            &self.key_type,
            crate::keys::host_key_type(),
            "uuid-keys` or `ulid-keys",
        )?;
        self.app_zone_checked()?;
        self.auto_close()?;
        self.prefix()?;
        self.channel_list()?;
        self.channel_default()?;
        self.max_category_depth()?;
        self.due_soon()?;
        self.due_skipped()?;
        self.link_ttl()?;
        self.max_link_depth()?;
        self.bucket()?;
        self.mimes()?;
        self.max_kilobytes()?;
        self.route_prefix()?;
        self.max_per_page()?;
        self.api_rate_limit()?;
        self.guest_rate_limit()?;
        self.bulk_max()?;
        self.requester_transition_names()?;
        self.defer_required_in()?;
        self.allowed_rules()?;
        self.guest_field_set()?;
        self.notification_url_template()?;
        for name in &self.notifications_off {
            if NotificationType::parse(name.trim()).is_none() {
                return Err(invalid("notifications.types", name, "a notification type"));
            }
        }
        Ok(())
    }

    /// The application's zone (`APP_TIMEZONE`); UTC when it names no zone (boot refuses that).
    #[must_use]
    pub fn app_zone(&self) -> laravel::time::tz::TimeZone {
        self.app_zone_checked().unwrap_or(laravel::time::tz::TimeZone::UTC)
    }

    fn app_zone_checked(&self) -> Result<laravel::time::tz::TimeZone, ConfigError> {
        let name = self.app_timezone.trim();
        if name.is_empty() {
            return Ok(laravel::time::tz::TimeZone::UTC);
        }
        laravel::time::tz::TimeZone::get(name).map_err(|_| {
            ConfigError::invalid(
                "app.timezone",
                name,
                "an IANA time zone such as UTC or Europe/Bratislava",
            )
        })
    }

    /// The auto-close delay; `None` is `off`.
    ///
    /// # Errors
    ///
    /// A value that is neither a positive ISO-8601 duration nor `off`.
    pub fn auto_close(&self) -> Result<Option<Duration>, ConfigError> {
        off_or_duration(
            "auto_close.after",
            &self.auto_close_after,
            "an ISO-8601 duration (P7D, PT12H) or off",
        )
    }

    /// The default priority, checked against `priorities`.
    ///
    /// # Errors
    ///
    /// A value none of the priorities has.
    pub fn default_priority_checked(&self, priorities: &crate::priorities::Priorities) -> Result<String, ConfigError> {
        let value = self.default_priority.trim();
        if priorities.get(value).is_some() {
            Ok(value.to_owned())
        } else {
            Err(invalid(
                "priority.default",
                value,
                "a value of the configured priorities",
            ))
        }
    }

    /// The reference prefix.
    ///
    /// # Errors
    ///
    /// A prefix that isn't an upper-case letter and up to nine upper-case letters or digits.
    pub fn prefix(&self) -> Result<String, ConfigError> {
        if is_reference_prefix(&self.reference_prefix) {
            Ok(self.reference_prefix.clone())
        } else {
            Err(invalid(
                "reference.prefix",
                &self.reference_prefix,
                "an upper-case letter followed by up to nine upper-case letters or digits",
            ))
        }
    }

    /// The intake channels; an empty list is the shipped one.
    ///
    /// # Errors
    ///
    /// A channel name that isn't snake case (at most 32 characters).
    pub fn channel_list(&self) -> Result<Vec<String>, ConfigError> {
        let mut channels = Vec::new();
        for channel in self.channels.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
            if !snake(channel, 32) {
                return Err(invalid("channels", channel, "a list of snake_case channel names"));
            }
            channels.push(channel.to_owned());
        }
        if channels.is_empty() {
            return Ok(SHIPPED_CHANNELS.iter().map(|c| (*c).to_owned()).collect());
        }
        Ok(channels)
    }

    /// The default channel.
    ///
    /// # Errors
    ///
    /// A channel the list doesn't hold.
    pub fn channel_default(&self) -> Result<String, ConfigError> {
        let channels = self.channel_list()?;
        let value = self.default_channel.trim();
        if value.is_empty() {
            return Ok(if channels.iter().any(|c| c == "api") {
                "api".to_owned()
            } else {
                channels.first().cloned().unwrap_or_default()
            });
        }
        if channels.iter().any(|c| c == value) {
            Ok(value.to_owned())
        } else {
            let allowed: Vec<&str> = channels.iter().map(String::as_str).collect();
            Err(ConfigError::not_one_of("tickets.default_channel", value, &allowed))
        }
    }

    /// The category depth cap.
    ///
    /// # Errors
    ///
    /// A value outside 1–50.
    pub fn max_category_depth(&self) -> Result<usize, ConfigError> {
        ranged("categories.max_depth", &self.categories_max_depth, 1, 50).map(|d| usize::try_from(d).unwrap_or(5))
    }

    /// The due-soon window; `None` is `off`.
    ///
    /// # Errors
    ///
    /// A value that is neither a positive duration nor `off`.
    pub fn due_soon(&self) -> Result<Option<Duration>, ConfigError> {
        off_or_duration(
            "due.soon_window",
            &self.due_soon_window,
            "an ISO-8601 duration (PT4H, P1D) or off",
        )
    }

    /// The unresolved categories the due sweep skips (unknown names are dropped, as PHP's list
    /// reader drops them).
    ///
    /// # Errors
    ///
    /// Never today; kept fallible like the other readers.
    pub fn due_skipped(&self) -> Result<Vec<StatusCategory>, ConfigError> {
        let mut skipped = Vec::new();
        for name in &self.due_skip_categories {
            if let Some(category) = StatusCategory::parse(name.trim())
                && category.is_unresolved()
                && !skipped.contains(&category)
            {
                skipped.push(category);
            }
        }
        Ok(skipped)
    }

    /// How long a guest link stays valid.
    ///
    /// # Errors
    ///
    /// A value that isn't a positive duration.
    pub fn link_ttl(&self) -> Result<Duration, ConfigError> {
        self.link_expiry(crate::support::dates::now())
            .and_then(|_| Duration::parse(&self.guest_link_ttl).ok_or_else(|| self.link_ttl_invalid()))
    }

    /// When a guest link issued at `now` expires.
    ///
    /// # Errors
    ///
    /// A value that isn't a positive duration, or one whose expiry the calendar can't hold.
    pub fn link_expiry(&self, now: laravel::time::Timestamp) -> Result<laravel::time::Timestamp, ConfigError> {
        Duration::parse(&self.guest_link_ttl)
            .and_then(|ttl| ttl.after_in(now, &self.app_zone()))
            .ok_or_else(|| self.link_ttl_invalid())
    }

    fn link_ttl_invalid(&self) -> ConfigError {
        invalid(
            "guests.link_ttl",
            &self.guest_link_ttl,
            "an ISO-8601 duration such as P30D",
        )
    }

    /// How deep the link cycle check goes.
    ///
    /// # Errors
    ///
    /// A value outside 1–1000.
    pub fn max_link_depth(&self) -> Result<usize, ConfigError> {
        ranged("links.max_depth", &self.links_max_depth, 1, 1000).map(|d| usize::try_from(d).unwrap_or(50))
    }

    /// The disk ticket attachments are stored on: `TICKETS_ATTACHMENTS_DISK`, `local` when
    /// blank (the PHP default).
    #[must_use]
    pub fn disk(&self) -> String {
        let disk = self.attachments_disk.trim();
        if disk.is_empty() {
            "local".to_owned()
        } else {
            disk.to_owned()
        }
    }

    /// The attachment bucket.
    ///
    /// # Errors
    ///
    /// A name of other than lower-case letters, digits, dashes and underscores.
    pub fn bucket(&self) -> Result<String, ConfigError> {
        let bucket = &self.attachments_bucket;
        let mut chars = bucket.chars();
        let valid = chars.next().is_some_and(|c| c.is_ascii_lowercase())
            && bucket.len() <= 64
            && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if valid {
            Ok(bucket.clone())
        } else {
            Err(invalid(
                "attachments.bucket",
                bucket,
                "a bucket name of lower-case letters, digits, dashes and underscores",
            ))
        }
    }

    /// The accepted mime types; empty accepts any (`none`).
    ///
    /// # Errors
    ///
    /// A value that isn't a mime type.
    pub fn mimes(&self) -> Result<Vec<String>, ConfigError> {
        let listed: Vec<&str> = self
            .attachments_mimes
            .iter()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty())
            .collect();
        if listed.len() == 1 && listed.first().is_some_and(|m| m.eq_ignore_ascii_case("none")) {
            return Ok(Vec::new());
        }
        let mut mimes = Vec::new();
        for mime in listed {
            let valid = mime.split_once('/').is_some_and(|(kind, sub)| {
                !kind.is_empty()
                    && !sub.is_empty()
                    && kind
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'))
                    && sub
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-' | '*'))
            });
            if !valid {
                return Err(invalid("attachments.mimes", mime, "a list of mime types"));
            }
            mimes.push(mime.to_owned());
        }
        if mimes.is_empty() {
            return Ok(DEFAULT_ATTACHMENT_MIMES.iter().map(|m| (*m).to_owned()).collect());
        }
        Ok(mimes)
    }

    /// The attachment size cap in kilobytes.
    ///
    /// # Errors
    ///
    /// A value below 1.
    pub fn max_kilobytes(&self) -> Result<u64, ConfigError> {
        ranged("attachments.max_kb", &self.attachments_max_kb, 1, i64::MAX / 1024)
            .map(|kb| u64::try_from(kb).unwrap_or(1))
    }

    /// The route prefix, trimmed of slashes.
    ///
    /// # Errors
    ///
    /// A prefix with other than letters, digits, dashes, dots, underscores and slashes.
    pub fn route_prefix(&self) -> Result<String, ConfigError> {
        let prefix = self.routes_prefix.trim_matches('/');
        if prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/'))
        {
            Ok(prefix.to_owned())
        } else {
            Err(invalid(
                "routes.prefix",
                prefix,
                "a URI prefix of letters, digits, dashes, dots and slashes",
            ))
        }
    }

    /// The largest page.
    ///
    /// # Errors
    ///
    /// A value outside 1–1000.
    pub fn max_per_page(&self) -> Result<u64, ConfigError> {
        ranged("routes.max_per_page", &self.routes_max_per_page, 1, 1000).map(|n| u64::try_from(n).unwrap_or(100))
    }

    /// The API rate limit.
    ///
    /// # Errors
    ///
    /// A value below 1.
    pub fn api_rate_limit(&self) -> Result<u32, ConfigError> {
        ranged("routes.rate_limit", &self.routes_rate_limit, 1, i64::from(u32::MAX))
            .map(|n| u32::try_from(n).unwrap_or(120))
    }

    /// The guest rate limit.
    ///
    /// # Errors
    ///
    /// A value below 1.
    pub fn guest_rate_limit(&self) -> Result<u32, ConfigError> {
        ranged(
            "routes.guest.rate_limit",
            &self.routes_guest_rate_limit,
            1,
            i64::from(u32::MAX),
        )
        .map(|n| u32::try_from(n).unwrap_or(30))
    }

    /// The bulk cap.
    ///
    /// # Errors
    ///
    /// A value outside 1–1000.
    pub fn bulk_max(&self) -> Result<usize, ConfigError> {
        ranged("routes.bulk.max", &self.routes_bulk_max, 1, 1000).map(|n| usize::try_from(n).unwrap_or(100))
    }

    /// The requester transitions.
    ///
    /// # Errors
    ///
    /// A name that isn't a snake-case transition name.
    pub fn requester_transition_names(&self) -> Result<Vec<String>, ConfigError> {
        let mut names: Vec<String> = Vec::new();
        for name in self
            .requester_transitions
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty())
        {
            if !snake(name, 64) {
                return Err(invalid(
                    "authorization.requester_transitions",
                    name,
                    "a list of transition names",
                ));
            }
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
        Ok(names)
    }

    /// The states that defer required fields (unknown states are dropped, as PHP's list
    /// reader drops them).
    ///
    /// # Errors
    ///
    /// Never today; kept fallible like the other readers.
    pub fn defer_required_in(&self) -> Result<Vec<String>, ConfigError> {
        let mut states: Vec<String> = Vec::new();
        for state in self.fields_defer_required_in.iter().map(|s| s.trim()) {
            if crate::lifecycle::has_state(state) && !states.iter().any(|s| s == state) {
                states.push(state.to_owned());
            }
        }
        Ok(states)
    }

    /// The rules a field definition may carry.
    ///
    /// # Errors
    ///
    /// A rule the package cannot enforce.
    pub fn allowed_rules(&self) -> Result<Vec<String>, ConfigError> {
        let rules: Vec<String> = self
            .fields_allowed_rules
            .iter()
            .map(|r| r.trim().to_ascii_lowercase())
            .filter(|r| !r.is_empty())
            .collect();
        if let Some(rule) = rules
            .iter()
            .find(|rule| !crate::support::rules::KNOWN.contains(&rule.as_str()))
        {
            return Err(invalid("fields.allowed_rules", rule, "rules the package can enforce"));
        }
        Ok(rules)
    }

    /// The guest fields, checked.
    ///
    /// # Errors
    ///
    /// An empty set, a bad name, a field both identifying and encrypted, or not exactly one
    /// display field.
    pub fn guest_field_set(&self) -> Result<Vec<GuestField>, ConfigError> {
        if self.guest_fields.is_empty() {
            return Err(invalid(
                "guests.fields",
                "[]",
                "a non-empty map of field name => definition",
            ));
        }
        for field in &self.guest_fields {
            let key = format!("guests.fields.{}", field.name);
            if !snake(&field.name, 64) {
                return Err(invalid(&key, &field.name, "a definition array under a snake_case name"));
            }
            if field.identifying && field.encrypted {
                return Err(invalid(
                    &key,
                    "identifying+encrypted",
                    "not both identifying and encrypted",
                ));
            }
            if let Some(rule) = crate::support::rules::unsupported(&field.rules) {
                return Err(invalid(
                    &format!("{key}.rules"),
                    &rule,
                    "a rule the package can enforce",
                ));
            }
        }
        if self.guest_fields.iter().filter(|field| field.display).count() != 1 {
            return Err(invalid(
                "guests.fields",
                "display",
                "a map with exactly one `display` field",
            ));
        }
        Ok(self.guest_fields.clone())
    }

    /// The notification URL template, checked.
    ///
    /// # Errors
    ///
    /// A template that doesn't make an http(s) URL.
    pub fn notification_url_template(&self) -> Result<Option<String>, ConfigError> {
        let template = self.notifications_url.trim();
        if template.is_empty() {
            return Ok(None);
        }
        Ok(Some(
            self.notification_url("TCK-1")?
                .map_or_else(String::new, |_| template.to_owned()),
        ))
    }

    /// The mail link of the ticket `reference`; `None` when no URL is configured.
    ///
    /// # Errors
    ///
    /// A template that doesn't make an http(s) URL.
    pub fn notification_url(&self, reference: &str) -> Result<Option<String>, ConfigError> {
        let template = self.notifications_url.trim();
        if template.is_empty() {
            return Ok(None);
        }
        let encoded: String = form_urlencoded::byte_serialize(reference.as_bytes())
            .collect::<String>()
            .replace('+', "%20");
        let url = template.replace("{reference}", &encoded);
        let lower = url.to_ascii_lowercase();
        let valid = (lower.starts_with("http://") || lower.starts_with("https://"))
            && url.len() > lower.find("://").map_or(0, |at| at + 3)
            && !url.chars().any(char::is_whitespace);
        if valid {
            Ok(Some(url))
        } else {
            Err(invalid(
                "notifications.url",
                template,
                "an http(s) URL, with {reference} where the ticket reference goes",
            ))
        }
    }

    /// Whether notification `kind` is switched on.
    #[must_use]
    pub fn notification_on(&self, kind: NotificationType) -> bool {
        !self.notifications_off.iter().any(|name| name.trim() == kind.as_str())
    }

    /// Whether any guest is ever notified.
    #[must_use]
    pub fn notifies_guests(&self) -> bool {
        self.notifications.0
            && self.notify_guests.0
            && NotificationType::ALL
                .iter()
                .any(|kind| kind.reaches_requesters() && self.notification_on(*kind))
    }

    /// The notification queue; `None` is the default queue.
    #[must_use]
    pub fn notification_queue(&self) -> Option<String> {
        let queue = self.notifications_queue.trim();
        (!queue.is_empty()).then(|| queue.to_owned())
    }

    /// The notification channels.
    #[must_use]
    pub fn notification_channels(&self) -> Vec<String> {
        let channels: Vec<String> = self
            .notifications_channels
            .iter()
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty())
            .collect();
        if channels.is_empty() {
            vec!["mail".to_owned()]
        } else {
            channels
        }
    }
}

fn off_or_duration(key: &str, raw: &str, expected: &str) -> Result<Option<Duration>, ConfigError> {
    if raw.trim().eq_ignore_ascii_case("off") {
        return Ok(None);
    }
    Duration::parse(raw)
        .map(Some)
        .ok_or_else(|| invalid(key, raw, expected))
}
