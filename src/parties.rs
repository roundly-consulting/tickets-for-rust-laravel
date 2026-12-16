//! Host models in the tickets' roles: requesters, assignees, watchers and projects (the PHP
//! twin's `tickets.requesters` / `assignables` / `watchables` / `projects` alias lists and the
//! `Assignee` / `TicketProject` contracts).
//!
//! Register each host type on the provider with its alias, the name the JSON API carries:
//!
//! ```ignore
//! TicketsServiceProvider::new()
//!     .requester::<User>("user")
//!     .assignable::<User>("user")
//!     .assignable::<Team>("team")
//!     .project::<Project>("project")
//! ```

use std::collections::BTreeMap;
use std::future::Future;
use std::marker::PhantomData;
use std::sync::{Arc, LazyLock, RwLock};

use laravel::model::Model;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::database::{SoftDeletable, query, query_without_trashed};
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use regex::Regex;
use serde::Serialize;

use crate::error::TicketsError;
use crate::keys::{self, HostKey};
use crate::models::{Ticket, TicketGuest};

/// A host model that can be a requester, a watcher or a message author: anything with a name.
/// The defaults read the `name` and `email` columns.
///
/// It builds on the toolkit's [`SoftDeletable`]: a model whose impl names a `DELETED_AT` column
/// reads as gone once trashed (no name, a null person in the resources, no notifications), as
/// PHP's `morphTo` with `SoftDeletes` does.
///
/// ```ignore
/// impl SoftDeletable for User {
///     const DELETED_AT: Option<&'static str> = Some("deleted_at"); // or `impl SoftDeletable for User {}`
/// }
///
/// impl TicketParty for User {}
/// ```
pub trait TicketParty: Model<Key = HostKey> + SoftDeletable + Serialize {
    /// The name shown on tickets (`name`, else none).
    fn ticket_display_name(&self) -> Option<String> {
        column_text(self, "name")
    }

    /// The address ticket mail goes to (`email`, else none: no mail).
    fn ticket_mail_address(&self) -> Option<String> {
        column_text(self, "email")
    }

    /// Whether the model can sign in, and so hold the agent ability. A team or a queue can't.
    fn can_be_agent(&self) -> bool {
        true
    }

    /// The tickets this model requested, kept ones only (the PHP `requestedTickets`).
    fn requested_tickets(&self) -> laravel::db::Builder<Ticket> {
        Ticket::query()
            .filter(crate::scopes::requested_by(&ModelRef::of(self)))
            .filter(Ticket::kept())
    }

    /// The tickets assigned to this model, kept ones only (the PHP `assignedTickets`).
    fn assigned_tickets(&self) -> laravel::db::Builder<Ticket> {
        Ticket::query()
            .filter(crate::scopes::assigned_to(&[ModelRef::of(self)]))
            .filter(Ticket::kept())
    }

    /// The tickets this model watches, kept ones only (the PHP `watchedTickets`).
    fn watched_tickets(&self) -> laravel::db::Builder<Ticket> {
        Ticket::query()
            .filter(crate::scopes::watched_by(&ModelRef::of(self)))
            .filter(Ticket::kept())
    }

    /// The tickets this model may see, kept ones only (the PHP `visibleTickets`).
    fn visible_tickets(&self) -> impl Future<Output = laravel::db::Builder<Ticket>> + Send
    where
        Self: Sync,
    {
        let reference = ModelRef::of(self);
        async move {
            Ticket::query()
                .filter(Box::pin(crate::scopes::visible_to(&reference)).await)
                .filter(Ticket::kept())
        }
    }

    /// A ticket this model requests, built through the manager (the PHP `openTicket`).
    fn open_ticket(&self) -> crate::manager::TicketBuilder {
        crate::tickets().make().requester(ModelRef::of(self))
    }
}

/// A host model a ticket can be assigned to: a user, a team, a queue (the PHP `Assignee`
/// contract with the `IsTicketAssignee` defaults).
pub trait TicketAssignee: TicketParty {
    /// The display name shown on the ticket (the display name, else the key).
    fn ticket_assignee_name(&self) -> String {
        self.ticket_display_name()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| Self::META.key.get(self).to_string())
    }

    /// Who is notified on the assignee's behalf (a team returns its members).
    fn ticket_notifiables(&self) -> impl Future<Output = laravel::Result<Vec<ModelRef>>> + Send {
        let me = ModelRef::new(Self::META.morph, keys::host_ref(Self::META.key.get(self)));
        async move { Ok(vec![me]) }
    }

    /// Whether the ticket may be assigned to this model: a model that can sign in when it is an
    /// agent for the ticket, anything else always.
    fn is_eligible_ticket_assignee(&self, ticket: &Ticket) -> impl Future<Output = laravel::Result<bool>> + Send {
        let me = ModelRef::new(Self::META.morph, keys::host_ref(Self::META.key.get(self)));
        let can_sign_in = self.can_be_agent();
        let ticket = ticket.clone();
        async move {
            if !can_sign_in {
                return Ok(true);
            }
            Ok(Box::pin(crate::support::visibility::is_agent_for(Some(&me), &ticket)).await)
        }
    }
}

/// A host model that groups tickets: a project, a product, a client account. Tickets keep a
/// reference sequence per project, prefixed with its key (`SUP-42`). Like [`TicketParty`] it
/// builds on the toolkit's [`SoftDeletable`].
pub trait TicketProject: Model<Key = HostKey> + SoftDeletable {
    /// The prefix: an upper-case letter, then up to nine upper-case letters or digits.
    fn ticket_reference_prefix(&self) -> String;

    /// The project's tickets, kept ones only (the PHP `HasTickets::tickets`).
    fn tickets(&self) -> laravel::db::Builder<Ticket> {
        Ticket::query()
            .filter(crate::scopes::in_project(Some(&ModelRef::of(self))))
            .filter(Ticket::kept())
    }

    /// The project's own categories, kept ones only (the PHP `ticketCategories`).
    fn ticket_categories(&self) -> laravel::db::Builder<crate::models::TicketCategory> {
        use crate::models::TicketCategory;
        TicketCategory::query()
            .filter(TicketCategory::project_type.eq(Some(Self::META.morph.to_owned())))
            .filter(TicketCategory::project_id.eq(Some(*Self::META.key.get(self))))
            .filter(TicketCategory::kept())
    }

    /// The project's own fields, kept ones only (the PHP `ticketFields`).
    fn ticket_fields(&self) -> laravel::db::Builder<crate::models::TicketField> {
        use crate::models::TicketField;
        TicketField::query()
            .filter(TicketField::project_type.eq(Some(Self::META.morph.to_owned())))
            .filter(TicketField::project_id.eq(Some(*Self::META.key.get(self))))
            .filter(TicketField::kept())
    }

    /// The project's own tags, kept ones only (the PHP `ticketTags`).
    fn ticket_tags(&self) -> laravel::db::Builder<crate::models::TicketTag> {
        use crate::models::TicketTag;
        TicketTag::query()
            .filter(TicketTag::project_type.eq(Some(Self::META.morph.to_owned())))
            .filter(TicketTag::project_id.eq(Some(*Self::META.key.get(self))))
            .filter(TicketTag::kept())
    }

    /// The manager scoped to this project (the PHP `ticketing`).
    fn ticketing(&self) -> crate::manager::ProjectTickets {
        crate::tickets().project(ModelRef::of(self))
    }

    /// A ticket in this project, built through the manager (the PHP `openTicket`).
    fn open_ticket(&self) -> crate::manager::TicketBuilder {
        self.ticketing().make()
    }
}

fn column_text<M: Serialize>(model: &M, column: &str) -> Option<String> {
    let value = serde_json::to_value(model).ok()?;
    value
        .get(column)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .filter(|text| !text.trim().is_empty())
}

/// A loaded host row, erased.
#[async_trait]
pub(crate) trait LoadedParty: Send + Sync {
    fn reference(&self) -> ModelRef;
    fn name(&self) -> Option<String>;
    fn mail(&self) -> Option<String>;
    fn can_be_agent(&self) -> bool;
    fn assignee_name(&self) -> Option<String> {
        None
    }
    fn prefix(&self) -> Option<String> {
        None
    }
    async fn notifiables(&self) -> laravel::Result<Vec<ModelRef>> {
        Ok(vec![self.reference()])
    }
    async fn eligible(&self, _ticket: &Ticket) -> laravel::Result<bool> {
        Ok(false)
    }
}

#[async_trait]
pub(crate) trait PartyType: Send + Sync {
    fn morph(&self) -> &'static str;
    /// The live row `key` names (trashed rows hidden, as PHP's `query()` and `morphTo`), `None`
    /// for a key of another type or spelling.
    async fn find(&self, key: &RefKey) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
        self.find_with(key, false).await
    }
    /// The row `key` names, trashed too with `with_trashed`: the model a PHP caller hands in
    /// itself (an assignee, a project, the signed-in user), which no scope filters.
    async fn find_with(&self, key: &RefKey, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>>;
}

/// `M`'s rows, trashed ones hidden unless `with_trashed`.
fn rows<M: SoftDeletable>(with_trashed: bool) -> laravel::db::Builder<M> {
    if with_trashed {
        query::<M>()
    } else {
        query_without_trashed::<M>()
    }
}

struct Requester<M>(PhantomData<fn() -> M>);
struct Assignable<M>(PhantomData<fn() -> M>);
struct Project<M>(PhantomData<fn() -> M>);

struct RequesterRow<M>(M);
struct AssignableRow<M>(M);
struct ProjectRow<M>(M);

#[async_trait]
impl<M: TicketParty> LoadedParty for RequesterRow<M> {
    fn reference(&self) -> ModelRef {
        ModelRef::new(M::META.morph, keys::host_ref(M::META.key.get(&self.0)))
    }
    fn name(&self) -> Option<String> {
        self.0.ticket_display_name()
    }
    fn mail(&self) -> Option<String> {
        self.0.ticket_mail_address()
    }
    fn can_be_agent(&self) -> bool {
        self.0.can_be_agent()
    }
}

#[async_trait]
impl<M: TicketAssignee> LoadedParty for AssignableRow<M> {
    fn reference(&self) -> ModelRef {
        ModelRef::new(M::META.morph, keys::host_ref(M::META.key.get(&self.0)))
    }
    fn name(&self) -> Option<String> {
        Some(self.0.ticket_assignee_name()).filter(|name| !name.trim().is_empty())
    }
    fn mail(&self) -> Option<String> {
        self.0.ticket_mail_address()
    }
    fn can_be_agent(&self) -> bool {
        self.0.can_be_agent()
    }
    fn assignee_name(&self) -> Option<String> {
        Some(self.0.ticket_assignee_name())
    }
    async fn notifiables(&self) -> laravel::Result<Vec<ModelRef>> {
        self.0.ticket_notifiables().await
    }
    async fn eligible(&self, ticket: &Ticket) -> laravel::Result<bool> {
        self.0.is_eligible_ticket_assignee(ticket).await
    }
}

#[async_trait]
impl<M: TicketProject> LoadedParty for ProjectRow<M> {
    fn reference(&self) -> ModelRef {
        ModelRef::new(M::META.morph, keys::host_ref(M::META.key.get(&self.0)))
    }
    fn name(&self) -> Option<String> {
        None
    }
    fn mail(&self) -> Option<String> {
        None
    }
    fn can_be_agent(&self) -> bool {
        false
    }
    fn prefix(&self) -> Option<String> {
        Some(self.0.ticket_reference_prefix())
    }
}

#[async_trait]
impl<M: TicketParty> PartyType for Requester<M> {
    fn morph(&self) -> &'static str {
        M::META.morph
    }
    async fn find_with(&self, key: &RefKey, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
        let Some(id) = keys::host(key) else {
            return Ok(None);
        };
        Ok(rows::<M>(with_trashed)
            .find(id)
            .await?
            .map(|row| Box::new(RequesterRow(row)) as Box<dyn LoadedParty>))
    }
}

#[async_trait]
impl<M: TicketAssignee> PartyType for Assignable<M> {
    fn morph(&self) -> &'static str {
        M::META.morph
    }
    async fn find_with(&self, key: &RefKey, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
        let Some(id) = keys::host(key) else {
            return Ok(None);
        };
        Ok(rows::<M>(with_trashed)
            .find(id)
            .await?
            .map(|row| Box::new(AssignableRow(row)) as Box<dyn LoadedParty>))
    }
}

#[async_trait]
impl<M: TicketProject> PartyType for Project<M> {
    fn morph(&self) -> &'static str {
        M::META.morph
    }
    async fn find_with(&self, key: &RefKey, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
        let Some(id) = keys::host(key) else {
            return Ok(None);
        };
        Ok(rows::<M>(with_trashed)
            .find(id)
            .await?
            .map(|row| Box::new(ProjectRow(row)) as Box<dyn LoadedParty>))
    }
}

/// The guest model as a requester (alias `guest`).
struct Guest;

struct GuestRow(TicketGuest, Option<String>, Option<String>);

#[async_trait]
impl LoadedParty for GuestRow {
    fn reference(&self) -> ModelRef {
        ModelRef::new(<TicketGuest as Model>::META.morph, keys::ticket_ref(&self.0.id))
    }
    fn name(&self) -> Option<String> {
        self.1.clone()
    }
    fn mail(&self) -> Option<String> {
        self.2.clone()
    }
    fn can_be_agent(&self) -> bool {
        false
    }
}

#[async_trait]
impl PartyType for Guest {
    fn morph(&self) -> &'static str {
        <TicketGuest as Model>::META.morph
    }
    async fn find_with(&self, key: &RefKey, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
        let Some(id) = keys::ticket(key) else {
            return Ok(None);
        };
        let guests = if with_trashed {
            TicketGuest::query()
        } else {
            TicketGuest::query().filter(TicketGuest::kept())
        };
        let Some(guest) = guests.find(id).await? else {
            return Ok(None);
        };
        let name = Box::pin(crate::support::guests::display_name(&guest)).await;
        let mail = Box::pin(crate::support::guests::mail_address(&guest)).await;
        Ok(Some(Box::new(GuestRow(guest, name, mail))))
    }
}

/// The alias lists.
#[derive(Clone, Default)]
pub(crate) struct Registry {
    pub requesters: BTreeMap<String, Arc<dyn PartyType>>,
    pub assignables: BTreeMap<String, Arc<dyn PartyType>>,
    pub watchables: Option<BTreeMap<String, Arc<dyn PartyType>>>,
    pub projects: BTreeMap<String, Arc<dyn PartyType>>,
}

static REGISTRY: LazyLock<RwLock<Registry>> = LazyLock::new(|| RwLock::new(Registry::default()));

static ALIAS: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_]{0,63}$").ok());

/// Whether `alias` is a valid alias (snake case, up to 64 characters).
#[must_use]
pub fn is_alias(alias: &str) -> bool {
    ALIAS.as_ref().is_some_and(|pattern| pattern.is_match(alias))
}

/// The role lists a provider registers.
#[derive(Clone, Default)]
pub struct Roles {
    pub(crate) registry: Registry,
}

impl std::fmt::Debug for Roles {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Roles")
            .field("requesters", &self.registry.requesters.keys().collect::<Vec<_>>())
            .field("assignables", &self.registry.assignables.keys().collect::<Vec<_>>())
            .field("projects", &self.registry.projects.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Roles {
    /// `M` may request tickets, as `alias`.
    pub fn requester<M: TicketParty>(&mut self, alias: &str) {
        self.registry
            .requesters
            .insert(alias.to_owned(), Arc::new(Requester::<M>(PhantomData)));
    }

    /// Tickets may be assigned to `M`, as `alias`.
    pub fn assignable<M: TicketAssignee>(&mut self, alias: &str) {
        self.registry
            .assignables
            .insert(alias.to_owned(), Arc::new(Assignable::<M>(PhantomData)));
    }

    /// `M` may watch tickets, as `alias` (once any watchable is named, only those may watch;
    /// otherwise requesters and assignables may).
    pub fn watchable<M: TicketParty>(&mut self, alias: &str) {
        self.registry
            .watchables
            .get_or_insert_with(BTreeMap::new)
            .insert(alias.to_owned(), Arc::new(Requester::<M>(PhantomData)));
    }

    /// `M` groups tickets, as `alias`.
    pub fn project<M: TicketProject>(&mut self, alias: &str) {
        self.registry
            .projects
            .insert(alias.to_owned(), Arc::new(Project::<M>(PhantomData)));
    }

    /// Every alias that is not snake case, by list.
    pub(crate) fn invalid_aliases(&self) -> Vec<(String, String)> {
        let lists = [
            ("requesters", &self.registry.requesters),
            ("assignables", &self.registry.assignables),
            ("projects", &self.registry.projects),
        ];
        let mut invalid: Vec<(String, String)> = lists
            .iter()
            .flat_map(|(kind, map)| {
                map.keys()
                    .filter(|alias| !is_alias(alias))
                    .map(|alias| ((*kind).to_owned(), alias.clone()))
            })
            .collect();
        if let Some(watchables) = &self.registry.watchables {
            invalid.extend(
                watchables
                    .keys()
                    .filter(|alias| !is_alias(alias))
                    .map(|alias| ("watchables".to_owned(), alias.clone())),
            );
        }
        invalid
    }

    /// Installs the lists (the provider's boot).
    pub(crate) fn install(&self) {
        if let Ok(mut registry) = REGISTRY.write() {
            *registry = self.registry.clone();
        }
    }
}

/// One alias list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Who may request tickets (always with `guest`).
    Requesters,
    /// Who tickets may be assigned to.
    Assignables,
    /// Who may watch tickets.
    Watchables,
    /// What groups tickets.
    Projects,
}

impl Kind {
    /// The list's name, as the PHP config key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Requesters => "requesters",
            Self::Assignables => "assignables",
            Self::Watchables => "watchables",
            Self::Projects => "projects",
        }
    }
}

pub(crate) fn map(kind: Kind) -> BTreeMap<String, Arc<dyn PartyType>> {
    let Ok(registry) = REGISTRY.read() else {
        return BTreeMap::new();
    };
    match kind {
        Kind::Requesters => {
            let mut map = registry.requesters.clone();
            map.entry("guest".to_owned())
                .or_insert_with(|| Arc::new(Guest) as Arc<dyn PartyType>);
            map
        }
        Kind::Assignables => registry.assignables.clone(),
        Kind::Projects => registry.projects.clone(),
        Kind::Watchables => {
            if let Some(watchables) = &registry.watchables {
                watchables.clone()
            } else {
                // The PHP default: assignables plus every requester type, `guest` included.
                let mut map = registry.assignables.clone();
                drop(registry);
                map.extend(self::map(Kind::Requesters));
                map
            }
        }
    }
}

/// An untrusted key as a bigint key: an integer, or text spelling one canonically (`"5"`; never
/// `"05"`, `"+5"` or `" 5"`, so one row never answers to many spellings).
#[must_use]
pub fn int_key(key: &RefKey) -> Option<i64> {
    key.as_int()
}

/// An untrusted key as this build's host key ([`HostKey`], `TICKETS_KEY_TYPE`), canonical
/// spellings only: an integer as [`int_key`] reads it, a UUID lowercase and hyphenated, a ULID in
/// one case.
#[must_use]
pub fn host_key(key: &RefKey) -> Option<HostKey> {
    keys::host(key)
}

/// The host row an `{alias, key}` pair names (the PHP `MorphAliases::resolve`).
///
/// # Errors
///
/// [`TicketsError::UnknownAlias`] for an alias the list does not hold, or a key no row has.
#[allow(dead_code)]
pub(crate) async fn resolve(kind: Kind, alias: &str, key: &RefKey) -> Result<Box<dyn LoadedParty>, TicketsError> {
    let types = map(kind);
    let unknown = || TicketsError::UnknownAlias {
        kind: kind.as_str().to_owned(),
        alias: alias.to_owned(),
        key: None,
    };
    let party = types.get(alias).ok_or_else(unknown)?;
    let missing = || TicketsError::UnknownAlias {
        kind: kind.as_str().to_owned(),
        alias: alias.to_owned(),
        key: Some(key.to_string()),
    };
    party.find(key).await?.ok_or_else(missing)
}

/// The alias `reference`'s type has in `kind`'s list.
#[must_use]
pub fn alias_for(kind: Kind, reference: &ModelRef) -> Option<String> {
    map(kind)
        .into_iter()
        .find(|(_, party)| party.morph() == reference.kind)
        .map(|(alias, _)| alias)
}

/// The alias of a person: looked up among requesters, assignables, then watchables.
#[must_use]
pub fn person_alias(reference: &ModelRef) -> Option<String> {
    [Kind::Requesters, Kind::Assignables, Kind::Watchables]
        .into_iter()
        .find_map(|kind| alias_for(kind, reference))
}

/// The registered type of `morph` in `kind`'s list.
pub(crate) fn type_of(kind: Kind, morph: &str) -> Option<Arc<dyn PartyType>> {
    map(kind).into_values().find(|party| party.morph() == morph)
}

/// Loads `reference` through the first list that knows its type (assignables first, so an
/// assignee's own name and notifiables apply).
pub(crate) async fn load(reference: &ModelRef) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
    for kind in [Kind::Assignables, Kind::Requesters, Kind::Watchables, Kind::Projects] {
        if let Some(party) = type_of(kind, &reference.kind) {
            return party.find(&reference.id).await;
        }
    }
    Ok(None)
}

/// Whether the registry knows the type of `reference` (so a missing row means it is gone).
pub(crate) fn is_known(reference: &ModelRef) -> bool {
    [Kind::Assignables, Kind::Requesters, Kind::Watchables, Kind::Projects]
        .into_iter()
        .any(|kind| type_of(kind, &reference.kind).is_some())
}

/// Loads `reference` as a live assignee (a trashed one reads as gone, as PHP's `morphTo`).
pub(crate) async fn load_assignee(reference: &ModelRef) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
    load_assignee_with(reference, false).await
}

/// Loads `reference` as an assignee, trashed too with `with_trashed`.
async fn load_assignee_with(reference: &ModelRef, with_trashed: bool) -> laravel::Result<Option<Box<dyn LoadedParty>>> {
    match type_of(Kind::Assignables, &reference.kind) {
        Some(party) => party.find_with(&reference.id, with_trashed).await,
        None => Ok(None),
    }
}

/// Whether `reference` names a registered type whose row is gone (deleted, or trashed): PHP's
/// `morphTo` reads `null` there. An unregistered type can't be checked and reads as present.
pub(crate) async fn is_gone(reference: &ModelRef) -> bool {
    is_known(reference) && matches!(Box::pin(load(reference)).await, Ok(None))
}

/// How a person is named (the PHP `DisplayName`): a guest by its display field, an assignee by
/// its assignee name, anything else by its name.
pub async fn display_name(reference: &ModelRef) -> Option<String> {
    let name = match Box::pin(load_assignee(reference)).await.ok().flatten() {
        Some(party) => party.assignee_name().or_else(|| party.name()),
        None => Box::pin(load(reference))
            .await
            .ok()
            .flatten()
            .and_then(|party| party.name()),
    };
    name.filter(|name| !name.trim().is_empty())
}

/// The short type name of a reference, for messages: the toolkit's PHP `class_basename`, after
/// any Rust path (`a::B`).
#[must_use]
pub fn basename(reference: &ModelRef) -> String {
    let kind = reference.kind.rsplit(':').next().unwrap_or(&reference.kind);
    package_toolkit_for_rust_laravel::reference::class_basename(kind).to_owned()
}

/// Whether `reference` can sign in, and so hold an ability: a guest never can, a registered
/// type as it says ([`TicketParty::can_be_agent`]), an unregistered one (an admin model the
/// host authenticates) can.
pub async fn can_be_agent(reference: &ModelRef) -> bool {
    if reference.kind == <TicketGuest as Model>::META.morph {
        return false;
    }
    let registered = [Kind::Assignables, Kind::Requesters, Kind::Watchables, Kind::Projects]
        .into_iter()
        .any(|kind| type_of(kind, &reference.kind).is_some());
    if !registered {
        return true;
    }
    // The user PHP's gate is handed, which no scope filters.
    let mut loaded = None;
    for kind in [Kind::Assignables, Kind::Requesters, Kind::Watchables, Kind::Projects] {
        if let Some(party) = type_of(kind, &reference.kind) {
            loaded = party.find_with(&reference.id, true).await.ok().flatten();
            break;
        }
    }
    loaded.is_some_and(|party| party.can_be_agent())
}

/// The reference prefix of a registered project (`None`: not a registered project, or no row).
pub(crate) async fn project_prefix(reference: &ModelRef) -> Result<Option<String>, TicketsError> {
    let Some(party) = type_of(Kind::Projects, &reference.kind) else {
        return Ok(None);
    };
    // The project PHP's caller hands in, which no scope filters.
    Ok(party.find_with(&reference.id, true).await?.and_then(|row| row.prefix()))
}

/// The assignee `reference` names, once it is a registered, eligible assignee (the PHP
/// `Assignees::assertAssignable`).
pub(crate) async fn assert_assignable(reference: &ModelRef, ticket: &Ticket) -> Result<ModelRef, TicketsError> {
    let not_an_assignee = || TicketsError::InvalidAssignee {
        key_message: "assignee.not_an_assignee",
        class: basename(reference),
    };
    // The assignee PHP's caller hands in, which no scope filters (the API resolves it live first).
    let party = Box::pin(load_assignee_with(reference, true))
        .await?
        .ok_or_else(not_an_assignee)?;
    if !party.eligible(ticket).await? {
        return Err(TicketsError::InvalidAssignee {
            key_message: "assignee.ineligible",
            class: basename(reference),
        });
    }
    Ok(party.reference())
}

/// Whether `reference` is a registered, eligible assignee.
pub(crate) async fn is_assignable(reference: &ModelRef, ticket: &Ticket) -> bool {
    Box::pin(assert_assignable(reference, ticket)).await.is_ok()
}

/// The people an assignee notifies (a team: its members); nobody for a registered assignee whose
/// row is gone or trashed (PHP's `morphTo` reads `null`).
pub(crate) async fn notifiables(reference: &ModelRef) -> Result<Vec<ModelRef>, TicketsError> {
    match Box::pin(load_assignee(reference)).await? {
        Some(party) => Ok(party.notifiables().await?),
        None if Box::pin(is_gone(reference)).await => Ok(Vec::new()),
        None => Ok(vec![reference.clone()]),
    }
}

/// The mail address of a person (a guest: its email field).
pub(crate) async fn mail_address(reference: &ModelRef) -> Option<String> {
    Box::pin(load(reference))
        .await
        .ok()
        .flatten()
        .and_then(|party| party.mail())
}
