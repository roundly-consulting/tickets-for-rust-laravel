//! The opt-in JSON API (`TICKETS_ROUTES=on`, the PHP twin's `routes/tickets.php`, controllers,
//! form requests and `TicketPolicy`), under `TICKETS_ROUTES_PREFIX`.
//!
//! Every route but the guest ones needs a signed-in user (`401` without one). A package error
//! answers `{message, code}` with its status (a refused transition adds `denials`, and a
//! throttled one a `Retry-After` header); invalid input answers `422 {message, errors}`.
//!
//! The provider mounts the routes once it knows the user type
//! ([`TicketsServiceProvider::api`](crate::TicketsServiceProvider::api) or
//! [`api_via`](crate::TicketsServiceProvider::api_via)), reading `TICKETS_ROUTES_PREFIX` and
//! `TICKETS_GUESTS` from the application's settings. The guest routes are always stateless (the
//! PHP `api` group): a signed link needs no session and no CSRF token.

pub mod guest;
pub(crate) mod input;
pub(crate) mod policy;
pub(crate) mod rules;

use comments_for_rust_laravel::Comment;
use indexmap::IndexMap;
use laravel::auth::{Authenticatable, Authenticate, RequestGuard};
use laravel::container::Registrar;
use laravel::http::middleware::Throttle;
use laravel::http::{Json, Middleware, Next, Request, Response, UploadedFile};
use laravel::model::Model;
use laravel::routing::{Params, Router};
use laravel::validation::ValidationError;
use media_library_for_rust_laravel::data::AddMedia;
use package_toolkit_for_rust_laravel::reference::{ModelRef, RefKey};
use serde_json::{Map, Value, json};

use crate::config::TicketsConfig;
use crate::data::{
    CategoryData, CreateTicket, FieldData, GuestData, ReplyData, Requester, TagData, TransitionData, UpdateCategory,
    UpdateField, UpdateTag, UpdateTicket,
};
use enums_for_rust_laravel::Helpers;

use crate::enums::{FieldType, LinkType};
use crate::error::TicketsError;
use crate::manager::TicketHandle;
use crate::models::{Ticket, TicketCategory, TicketField, TicketLink, TicketTag};
use crate::parties::{self, Kind};
use crate::resources::{self, Viewer};
use input::Input;

/// A user type the API can serve: its key is this build's [`HostKey`](crate::HostKey)
/// (`TICKETS_KEY_TYPE`), as the ticket tables store host keys.
pub trait ApiUser: Authenticatable + Model<Key = crate::keys::HostKey> + Clone + Send + Sync + 'static {}

impl<U: Authenticatable + Model<Key = crate::keys::HostKey> + Clone + Send + Sync + 'static> ApiUser for U {}

/// A route's outcome before it becomes a response.
type Outcome = Result<Response, TicketsError>;

/// How many tickets a page holds when none is asked for (the PHP `DEFAULT_PER_PAGE`).
const DEFAULT_PER_PAGE: u64 = 20;

/// How many files one request may attach (the PHP `Attachments::MAX_FILES`).
const MAX_FILES: usize = 10;

const REFERENCE_MAX: usize = 32;

fn per_minute(limit: u32) -> u32 {
    limit.max(1)
}

/// The API throttle (`tickets-api`), after authentication: it counts each signed-in user, as
/// the PHP limiter keys by user, and reads its limit per request.
struct ApiThrottle<U>(std::marker::PhantomData<fn() -> U>);

impl<U> ApiThrottle<U> {
    const fn new() -> Self {
        Self(std::marker::PhantomData)
    }
}

impl<U> Clone for ApiThrottle<U> {
    fn clone(&self) -> Self {
        Self::new()
    }
}

impl<U: ApiUser> Middleware for ApiThrottle<U> {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let limit = TicketsConfig::current().api_rate_limit().unwrap_or(120);
        let throttle = Throttle::per_minute(per_minute(limit)).bucket("tickets-api");
        let throttle = match request.user::<U>().await? {
            Some(user) => throttle.by(format!("{}:{}", U::META.morph, U::META.key.get(&user))),
            None => throttle,
        };
        throttle.handle(request, next).await
    }
}

/// The routes' prefix (`TICKETS_ROUTES_PREFIX`), from the application's settings: the provider
/// mounts the routes before any request (or `Context`) exists.
fn prefix(config: &TicketsConfig) -> String {
    let prefix = config.route_prefix().unwrap_or_default();
    if prefix.is_empty() {
        String::new()
    } else {
        format!("/{prefix}")
    }
}

/// Mounts the API in the `web` group, behind `Authenticate` (the session guard).
pub(crate) fn register<U: ApiUser>(app: &mut Registrar) {
    let config = app.config().section::<TicketsConfig>().clone();
    let prefix = prefix(&config);
    let api = prefix.clone();
    app.routing().web(move |route| {
        route.prefix(&api).group(|route| {
            route
                .middleware(Authenticate)
                .middleware(ApiThrottle::<U>::new())
                .group(routes::<U>);
        });
    });
    mount_guests(app, &config, prefix);
}

/// Mounts the API behind the request guard `G` (API tokens), stateless.
pub(crate) fn register_via<U: ApiUser, G: RequestGuard<User = U>>(app: &mut Registrar) {
    let config = app.config().section::<TicketsConfig>().clone();
    let prefix = prefix(&config);
    let api = prefix.clone();
    app.routing().routes(move |route| {
        route.prefix(&api).group(|route| {
            route
                .middleware(Authenticate::via::<G>())
                .middleware(ApiThrottle::<U>::new())
                .group(routes::<U>);
        });
    });
    mount_guests(app, &config, prefix);
}

/// The guest routes, when `TICKETS_GUESTS` is on: signed links, no sign-in, stateless in both
/// modes (the PHP `api` group).
fn mount_guests(app: &mut Registrar, config: &TicketsConfig, prefix: String) {
    if config.guests.0 {
        app.routing().routes(move |route| {
            route.prefix(&prefix).group(guest::routes);
        });
    }
}

/// Every signed-in route (the PHP `tickets.*` names), without authentication middleware: each
/// answers `401` without a signed-in user.
fn routes<U: ApiUser>(route: &mut Router) {
    route.get("/tickets", tickets_index::<U>);
    route.post("/tickets", tickets_store::<U>);
    route.post("/tickets/bulk", bulk::<U>);
    route.get("/tickets/{ticket}", tickets_show::<U>);
    route.patch("/tickets/{ticket}", tickets_update::<U>);
    route.delete("/tickets/{ticket}", tickets_destroy::<U>);
    route.post("/tickets/{ticket}/restore", tickets_restore::<U>);
    route.get("/tickets/{ticket}/transitions", transitions_index::<U>);
    route.post("/tickets/{ticket}/transitions/{transition}", transitions_store::<U>);
    route.put("/tickets/{ticket}/assignee", assignee_update::<U>);
    route.delete("/tickets/{ticket}/assignee", assignee_destroy::<U>);
    route.get("/tickets/{ticket}/comments", comments_index::<U>);
    route.post("/tickets/{ticket}/replies", replies_store::<U>);
    route.post("/tickets/{ticket}/notes", notes_store::<U>);
    route.patch("/tickets/{ticket}/comments/{comment}", comments_update::<U>);
    route.delete("/tickets/{ticket}/comments/{comment}", comments_destroy::<U>);
    route.get("/tickets/{ticket}/fields", fields_index::<U>);
    route.put("/tickets/{ticket}/fields", fields_update::<U>);
    route.get("/tickets/{ticket}/watchers", watchers_index::<U>);
    route.post("/tickets/{ticket}/watchers", watchers_store::<U>);
    route.delete("/tickets/{ticket}/watchers/{watcher}", watchers_destroy::<U>);
    route.post("/tickets/{ticket}/watch", watch::<U>);
    route.delete("/tickets/{ticket}/watch", unwatch::<U>);
    route.put("/tickets/{ticket}/tags", tags_sync::<U>);
    route.get("/tickets/{ticket}/links", links_index::<U>);
    route.post("/tickets/{ticket}/links", links_store::<U>);
    route.delete("/tickets/{ticket}/links/{link}", links_destroy::<U>);
    route.post("/tickets/{ticket}/merge", merge::<U>);
    route.get("/tickets/{ticket}/attachments", attachments_index::<U>);
    route.post("/tickets/{ticket}/attachments", attachments_store::<U>);
    route.get("/tickets/{ticket}/attachments/{media}", attachments_show::<U>);
    route.delete("/tickets/{ticket}/attachments/{media}", attachments_destroy::<U>);
    route.get("/tickets/{ticket}/activity", activity::<U>);
    route.get("/ticket-categories", categories_index::<U>);
    route.post("/ticket-categories", categories_store::<U>);
    route.get("/ticket-categories/{category}", categories_show::<U>);
    route.patch("/ticket-categories/{category}", categories_update::<U>);
    route.delete("/ticket-categories/{category}", categories_destroy::<U>);
    route.post("/ticket-categories/{category}/move", categories_move::<U>);
    route.get("/ticket-fields", admin_fields_index::<U>);
    route.post("/ticket-fields", admin_fields_store::<U>);
    route.get("/ticket-fields/{field}", admin_fields_show::<U>);
    route.patch("/ticket-fields/{field}", admin_fields_update::<U>);
    route.delete("/ticket-fields/{field}", admin_fields_destroy::<U>);
    route.get("/ticket-tags", admin_tags_index::<U>);
    route.post("/ticket-tags", admin_tags_store::<U>);
    route.patch("/ticket-tags/{tag}", admin_tags_update::<U>);
    route.delete("/ticket-tags/{tag}", admin_tags_destroy::<U>);
}

// ---- responses ----

fn json(status: u16, body: Value) -> Response {
    Response::new(Json(body)).with_status(status)
}

fn data(status: u16, body: Value) -> Response {
    let mut wrapped = Map::new();
    wrapped.insert("data".to_owned(), body);
    json(status, Value::Object(wrapped))
}

fn no_content() -> Response {
    Response::new("").with_status(204)
}

fn status_of(error: &TicketsError) -> u16 {
    laravel::Error::from(error.clone()).status().as_u16()
}

/// The error's body (the PHP `ErrorResponse::from`).
pub(crate) fn error_response(error: &TicketsError) -> Response {
    if let TicketsError::Validation(errors) = error {
        return json(422, json!({ "message": error.to_string(), "errors": errors }));
    }
    let mut body = Map::new();
    body.insert("message".to_owned(), json!(error.to_string()));
    body.insert("code".to_owned(), json!(error.code()));
    let mut status = status_of(error);
    let mut retry = None;
    if let TicketsError::Lifecycle(lifecycle_for_rust_laravel::LifecycleError::TransitionDenied(decision)) = error {
        body.insert("denials".to_owned(), json!(decision.denials));
        let now = crate::support::dates::now();
        let seconds = decision
            .retry_after
            .map(|at| at.duration_since(now).as_secs_f64().ceil())
            .filter(|seconds| *seconds > 0.0);
        status = if seconds.is_some() { 429 } else { 422 };
        retry = seconds;
    }
    let response = json(status, Value::Object(body));
    match retry {
        Some(seconds) => response.with_header("Retry-After", format!("{seconds:.0}")),
        None => response,
    }
}

/// The handler's answer: a package error becomes `{message, code}`.
fn respond(outcome: Outcome) -> laravel::Result<Response> {
    match outcome {
        Ok(response) => Ok(response),
        Err(TicketsError::Framework(error)) => Err(error),
        Err(error) if status_of(&error) < 500 => Ok(error_response(&error)),
        Err(error) => Err(error.into()),
    }
}

fn unauthenticated() -> TicketsError {
    TicketsError::Framework(laravel::abort_with(401, "Unauthenticated."))
}

fn not_found() -> TicketsError {
    TicketsError::Framework(laravel::abort(laravel::http::StatusCode::NOT_FOUND))
}

/// A record key in a route: canonical digits only (`5`, never `05`).
fn is_key(text: &str) -> bool {
    package_toolkit_for_rust_laravel::reference::parse_int_key(text).is_some()
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.len() <= 18 && text.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_reference(text: &str) -> bool {
    let Some((head, tail)) = text.split_once('-') else {
        return false;
    };
    let mut head_chars = head.chars();
    head_chars.next().is_some_and(|first| first.is_ascii_uppercase())
        && head.len() <= 10
        && head_chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && is_digits(tail)
}

fn is_transition_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && text.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// The host row an `{alias, key}` pair names.
async fn resolve(kind: Kind, reference: Option<(String, String)>) -> Result<Option<ModelRef>, TicketsError> {
    let Some((alias, key)) = reference else {
        return Ok(None);
    };
    let party = Box::pin(parties::resolve(kind, &alias, &RefKey::String(key))).await?;
    Ok(Some(party.reference()))
}

// ---- the call ----

/// One API request: who asks.
struct Call {
    viewer: Viewer,
}

impl Call {
    async fn new<U: ApiUser>(request: &Request) -> Result<Self, TicketsError> {
        let user = request.user::<U>().await?.ok_or_else(unauthenticated)?;
        Ok(Self {
            viewer: Viewer::user(ModelRef::of(&user)).await,
        })
    }

    fn model(&self) -> ModelRef {
        self.viewer.model.clone()
    }

    fn handle(&self, ticket: &Ticket) -> TicketHandle {
        crate::tickets().for_ticket(ticket).by(Some(self.model()))
    }

    async fn ticket(&self, reference: &str, with_trashed: bool) -> Result<Ticket, TicketsError> {
        find_ticket(reference, with_trashed).await
    }

    /// The ticket, once the viewer may see it. Handlers that validate a body call this first, so
    /// a missing and an invisible ticket answer alike (404) whatever the body.
    async fn visible(&self, reference: &str) -> Result<Ticket, TicketsError> {
        let ticket = find_ticket(reference, false).await?;
        policy::view(&self.viewer, &ticket).await?;
        Ok(ticket)
    }

    async fn detailed(&self, ticket: &Ticket) -> Outcome {
        let fresh = find_ticket(&ticket.reference, true).await?;
        Ok(data(
            200,
            Box::pin(resources::ticket(&fresh, &self.viewer, true)).await?,
        ))
    }

    async fn allows(&self, ability: &str) -> bool {
        Box::pin(crate::authorization::allows(ability, Some(&self.viewer.model))).await
    }
}

/// The ticket with this reference (the PHP `Controller::ticket`).
pub(crate) async fn find_ticket(reference: &str, with_trashed: bool) -> Result<Ticket, TicketsError> {
    let missing = || TicketsError::TicketNotFound {
        reference: reference.to_owned(),
    };
    if !is_reference(reference) {
        return Err(missing());
    }
    let mut query = Ticket::query().filter(Ticket::reference.eq(reference.to_owned()));
    if !with_trashed {
        query = query.filter(Ticket::kept());
    }
    query.first().await?.ok_or_else(missing)
}

async fn uploads(request: &Request, key: &str) -> Result<Vec<AddMedia>, TicketsError> {
    // An upload that doesn't parse (a single file under `attachments`, text under `file`) is a
    // 422 on its field, as PHP's `array`/`file` rules answer; never a silently dropped file.
    let files: Files = match request.validate().await {
        Ok(files) => files,
        Err(ValidationError::Invalid(found)) => {
            let mut keyed = crate::error::FieldErrors::new();
            for (name, messages) in found.errors() {
                keyed.insert(name.clone(), messages.clone());
            }
            return Err(TicketsError::Validation(keyed));
        }
        Err(ValidationError::Failed(error)) => return Err(TicketsError::lift(error)),
    };
    let list = if key == "file" {
        files.file.into_iter().collect()
    } else {
        files.attachments.unwrap_or_default()
    };
    if list.len() > MAX_FILES {
        return Err(TicketsError::invalid(
            key,
            format!(
                "The {} field must not have more than {MAX_FILES} items.",
                crate::support::text::attribute(key)
            ),
        ));
    }
    let mut media = Vec::new();
    for file in list {
        let bytes = file
            .bytes()
            .await
            .map_err(|error| TicketsError::Framework(laravel::Error::from(error)))?;
        media.push(AddMedia::from_bytes(bytes, file.client_name().to_owned()));
    }
    Ok(media)
}

/// The uploaded files of a request.
#[derive(Default, serde::Deserialize, laravel::validation::Validate)]
#[validate(anyone)]
struct Files {
    #[serde(default)]
    attachments: Option<Vec<UploadedFile>>,
    file: Option<UploadedFile>,
}

// ---- tickets ----

async fn tickets_index<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let max = TicketsConfig::current().max_per_page()?;
            let mut input = Input::of(&request);
            let bound = format!("max:{max}");
            input.rules("per_page", &["nullable", "integer", "min:1", &bound]);
            input.rules("page", &["nullable", "integer", "min:1"]);
            let input = input.finish()?;
            policy::view_any(&call.viewer).await?;
            let per_page = input
                .integer("per_page")
                .and_then(|value| u64::try_from(value).ok())
                .unwrap_or_else(|| DEFAULT_PER_PAGE.min(max));
            let manage = call.allows(&TicketsConfig::current().ability_manage).await;
            let raw = request.uri().query().unwrap_or_default().to_owned();
            let query = Box::pin(crate::index::tickets(&raw, &call.viewer, manage)).await?;
            let page = query.order_by(Ticket::id.asc()).paginate(per_page).await?;
            let mut rows = Vec::new();
            for ticket in page.items() {
                rows.push(Box::pin(resources::ticket(ticket, &call.viewer, false)).await?);
            }
            Ok(json(200, paginated(&page, &rows)))
        }
        .await,
    )
}

/// A paginator as a resource collection: `{data, links, meta}`.
fn paginated<T: serde::Serialize>(page: &laravel::pagination::Paginator<T>, rows: &[Value]) -> Value {
    let flat = serde_json::to_value(page).unwrap_or(Value::Null);
    let take = |key: &str| flat.get(key).cloned().unwrap_or(Value::Null);
    json!({
        "data": rows,
        "links": {
            "first": take("first_page_url"),
            "last": take("last_page_url"),
            "prev": take("prev_page_url"),
            "next": take("next_page_url"),
        },
        "meta": {
            "current_page": take("current_page"),
            "from": take("from"),
            "last_page": take("last_page"),
            "links": take("links"),
            "path": take("path"),
            "per_page": take("per_page"),
            "to": take("to"),
            "total": take("total"),
        },
    })
}

const AGENT_ONLY: [&str; 6] = ["requester", "guest", "assignee", "due_at", "tags", "watchers"];

async fn tickets_store<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(Box::pin(tickets_store_call::<U>(&request)).await)
}

// One rule per PHP `StoreTicketRequest` field.
#[allow(clippy::too_many_lines)]
async fn tickets_store_call<U: ApiUser>(request: &Request) -> Outcome {
    let call = Call::new::<U>(request).await?;
    policy::create(&call.viewer).await?;
    let mut input = Input::of(request);
    input.rules("subject", &["required", "string", "max:255"]);
    input.rules("description", &["nullable", "string", "max:65535"]);
    input.reference_rules("requester", false);
    input.rules("guest", &["nullable", "array", "prohibits:requester"]);
    input.rules("guest.*", &["nullable", "scalar"]);
    input.rules("category_id", &["nullable", "integer", "min:1"]);
    input.rules("priority", &["nullable", "string", "max:32"]);
    input.reference_rules("project", false);
    input.reference_rules("assignee", false);
    input.rules("due_at", &["nullable", "date", "after:now"]);
    input.rules("channel", &["nullable", "string", "max:32"]);
    input.rules("fields", &["nullable", "array"]);
    input.rules("tags", &["nullable", "array", "max:50"]);
    input.rules("tags.*", &["string", "max:64"]);
    input.rules("watchers", &["nullable", "array", "max:50"]);
    input.rules("watchers.*", &["array:type,id"]);
    input.rules("watchers.*.type", &["required", "string", "max:255"]);
    input.rules("watchers.*.id", &["required", "key"]);
    let input = input.finish()?;
    let attachments = uploads(request, "attachments").await?;
    if AGENT_ONLY.iter().any(|key| input.value(key).is_some()) && !call.viewer.is_agent() {
        return Err(TicketsError::Forbidden);
    }
    let assignee = resolve(Kind::Assignables, input.reference("assignee")).await?;
    if let Some(assignee) = &assignee
        && !call.viewer.is(assignee)
        && !call.allows(&TicketsConfig::current().ability_assign).await
    {
        return Err(TicketsError::Forbidden);
    }
    let requester = if input.value("guest").is_some() {
        let fields: IndexMap<String, Value> = input
            .map("guest")
            .into_iter()
            .map(|(name, value)| {
                let scalar = if value.is_array() || value.is_object() {
                    Value::Null
                } else {
                    value
                };
                (name, scalar)
            })
            .collect();
        Requester::Guest(GuestData::new(fields))
    } else {
        Requester::Party(
            resolve(Kind::Requesters, input.reference("requester"))
                .await?
                .unwrap_or_else(|| call.model()),
        )
    };
    let mut watchers = Vec::new();
    for reference in input.references("watchers") {
        if let Some(watcher) = resolve(Kind::Watchables, Some(reference)).await? {
            watchers.push(watcher);
        }
    }
    let create = CreateTicket {
        subject: input.string("subject").unwrap_or_default(),
        requester: Some(requester),
        description: input.string("description"),
        category: input.integer("category_id"),
        priority: input.string("priority"),
        project: resolve(Kind::Projects, input.reference("project")).await?,
        assignee,
        due_at: input.string("due_at").as_deref().and_then(crate::support::dates::parse),
        channel: input.string("channel"),
        actor: Some(call.model()),
        system: false,
        fields: input.map("fields"),
        tags: input.strings("tags").into_iter().map(Into::into).collect(),
        watchers,
        attachments,
        meta: Map::new(),
        defer_required_fields: false,
    };
    let ticket = Box::pin(crate::tickets().create(create)).await?;
    let fresh = find_ticket(&ticket.reference, true).await?;
    Ok(data(
        201,
        Box::pin(resources::ticket(&fresh, &call.viewer, true)).await?,
    ))
}

async fn tickets_show<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            call.detailed(&ticket).await
        }
        .await,
    )
}

async fn tickets_update<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let mut input = Input::of(&request);
            input.rules("subject", &["sometimes", "required", "string", "max:255"]);
            input.rules("description", &["sometimes", "nullable", "string", "max:65535"]);
            input.rules("priority", &["sometimes", "required", "string", "max:32"]);
            input.rules("category_id", &["sometimes", "nullable", "integer", "min:1"]);
            input.rules("due_at", &["sometimes", "nullable", "date", "after:now"]);
            input.reference_rules("requester", false);
            input.rules("requester", &["sometimes", "required", "array:type,id"]);
            let input = input.finish()?;
            let touched: Vec<&str> = [
                ("subject", "subject"),
                ("description", "description"),
                ("priority", "priority"),
                ("category_id", "category"),
                ("due_at", "due_at"),
                ("requester", "requester"),
            ]
            .into_iter()
            .filter(|(key, _)| input.sent(key))
            .map(|(_, name)| name)
            .collect();
            policy::update(&call.viewer, &ticket, &touched).await?;
            let requester = if input.sent("requester") {
                resolve(Kind::Requesters, input.reference("requester"))
                    .await?
                    .map(Requester::Party)
            } else {
                None
            };
            let update = UpdateTicket {
                subject: input
                    .sent("subject")
                    .then(|| input.string("subject").unwrap_or_default()),
                description: input.sent("description").then(|| input.string("description")),
                priority: input
                    .sent("priority")
                    .then(|| input.string("priority").unwrap_or_default()),
                category: input.sent("category_id").then(|| input.integer("category_id")),
                due_at: input
                    .sent("due_at")
                    .then(|| input.string("due_at").as_deref().and_then(crate::support::dates::parse)),
                requester,
                meta: None,
            };
            Box::pin(call.handle(&ticket).update(update)).await?;
            call.detailed(&ticket).await
        }
        .await,
    )
}

async fn tickets_destroy<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::delete(&call.viewer, &ticket).await?;
            Box::pin(call.handle(&ticket).delete()).await?;
            Ok(no_content())
        }
        .await,
    )
}

async fn tickets_restore<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, true).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::restore(&call.viewer, &ticket).await?;
            Box::pin(call.handle(&ticket).restore()).await?;
            call.detailed(&ticket).await
        }
        .await,
    )
}

// ---- bulk ----

const BULK_ACTIONS: &str = "in:assign,unassign,transition,priority,tags";

async fn bulk<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(Box::pin(bulk_call::<U>(&request)).await)
}

async fn bulk_call<U: ApiUser>(request: &Request) -> Outcome {
    let call = Call::new::<U>(request).await?;
    let mut input = Input::of(request);
    let max = format!("max:{}", TicketsConfig::current().bulk_max()?);
    input.rules("action", &["required", "string", BULK_ACTIONS]);
    input.rules("tickets", &["required", "array", "min:1", &max]);
    input.rules("tickets.*", &["required", "string", "max:32", "distinct"]);
    input.reference_rules("assignee", false);
    input.rules("claim", &["nullable", "boolean"]);
    input.rules(
        "transition",
        &[
            "required_if:action,transition",
            "nullable",
            "string",
            "regex:/^[a-z][a-z0-9_]{0,63}$/",
        ],
    );
    input.rules("reason", &["nullable", "string", "max:5000"]);
    input.rules("payload", &["nullable", "array"]);
    input.rules(
        "priority",
        &["required_if:action,priority", "nullable", "string", "max:32"],
    );
    input.rules("tags", &["required_if:action,tags", "nullable", "array:attach,detach"]);
    for key in ["tags.attach", "tags.detach"] {
        input.rules(key, &["nullable", "array", "max:50"]);
        input.rules(&format!("{key}.*"), &["string", "max:64"]);
    }
    let input = input.finish()?;
    if input.string("action").as_deref() == Some("assign")
        && input.value("assignee").is_none()
        && input.flag("claim") != Some(true)
    {
        return Err(TicketsError::invalid(
            "assignee",
            format!("The {} field is required.", crate::support::text::attribute("assignee")),
        ));
    }
    let mut results = Vec::new();
    for reference in input.strings("tickets") {
        let entry = match Box::pin(bulk_one(&call, &input, &reference)).await {
            Ok(()) => json!({"ticket": reference, "ok": true, "status": 200}),
            Err(TicketsError::Framework(error)) => return Err(TicketsError::Framework(error)),
            Err(error) if status_of(&error) >= 500 => return Err(error),
            Err(error) => {
                let code = if matches!(error, TicketsError::Validation(_)) {
                    "validation_failed".to_owned()
                } else {
                    error.code()
                };
                let status = match &error {
                    TicketsError::Validation(_) => 422,
                    TicketsError::Lifecycle(lifecycle_for_rust_laravel::LifecycleError::TransitionDenied(decision)) => {
                        let now = crate::support::dates::now();
                        if decision.retry_after.is_some_and(|at| at > now) {
                            429
                        } else {
                            422
                        }
                    }
                    other => status_of(other),
                };
                json!({"ticket": reference, "ok": false, "status": status, "code": code, "message": error.to_string()})
            }
        };
        results.push(entry);
    }
    Ok(data(200, Value::Array(results)))
}

async fn bulk_one(call: &Call, input: &Input, reference: &str) -> Result<(), TicketsError> {
    let ticket = call.ticket(reference, false).await?;
    policy::view(&call.viewer, &ticket).await?;
    let mut handle = call.handle(&ticket);
    match input.string("action").as_deref().unwrap_or_default() {
        "assign" => {
            let claims = input.flag("claim") == Some(true);
            let assignee = if claims {
                call.model()
            } else {
                resolve(Kind::Assignables, input.reference("assignee"))
                    .await?
                    .unwrap_or_else(|| call.model())
            };
            policy::assign(&call.viewer, &ticket, Some(&assignee)).await?;
            if claims {
                Box::pin(handle.claim()).await?;
            } else {
                Box::pin(handle.assign(assignee)).await?;
            }
        }
        "unassign" => {
            policy::unassign(&call.viewer, &ticket).await?;
            Box::pin(handle.unassign()).await?;
        }
        "transition" => {
            let name = input.string("transition").unwrap_or_default();
            policy::transition(&call.viewer, &ticket, Some(&name)).await?;
            Box::pin(handle.transition(transition_data(name, input))).await?;
        }
        "priority" => {
            policy::update(&call.viewer, &ticket, &["priority"]).await?;
            Box::pin(handle.prioritize(input.string("priority").unwrap_or_default())).await?;
        }
        _ => {
            policy::tag(&call.viewer, &ticket).await?;
            let mut tags = handle.tags();
            Box::pin(tags.attach(input.strings("tags.attach"))).await?;
            Box::pin(tags.detach(input.strings("tags.detach"))).await?;
        }
    }
    Ok(())
}

fn transition_data(name: String, input: &Input) -> TransitionData {
    let mut data = TransitionData::new(name);
    data.reason = input.string("reason");
    data.payload = input.map("payload").into_iter().collect();
    data
}

// ---- transitions ----

/// The transitions the viewer may run now, as the API lists them.
pub(crate) async fn available(
    ticket: &Ticket,
    viewer: &Viewer,
    requester_side: Option<&ModelRef>,
) -> Result<Vec<Value>, TicketsError> {
    let handle = crate::tickets().for_ticket(ticket).by(Some(viewer.model.clone()));
    let mut listed = Vec::new();
    for transition in Box::pin(handle.available_transitions()).await? {
        let may = match requester_side {
            Some(guest) => rules::requester_may(guest, ticket, Some(&transition.name)).await,
            None => policy::transition(viewer, ticket, Some(&transition.name)).await.is_ok(),
        };
        if may {
            listed.push(json!({
                "name": transition.name,
                "label": transition.label,
                "to": transition.to,
                "to_label": transition.to_label,
                "requires_reason": transition.requires_reason,
                "payload": transition.payload_fields,
            }));
        }
    }
    Ok(listed)
}

async fn transitions_index<U: ApiUser>(
    Params(reference): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            Ok(data(200, Value::Array(available(&ticket, &call.viewer, None).await?)))
        }
        .await,
    )
}

async fn transitions_store<U: ApiUser>(
    Params((reference, name)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            if !is_transition_name(&name) {
                return Err(not_found());
            }
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.rules("reason", &["nullable", "string", "max:5000"]);
            input.rules("payload", &["nullable", "array"]);
            let input = input.finish()?;
            policy::transition(&call.viewer, &ticket, Some(&name)).await?;
            Box::pin(call.handle(&ticket).transition(transition_data(name.clone(), &input))).await?;
            call.detailed(&ticket).await
        }
        .await,
    )
}

// ---- assignment ----

async fn assignee_update<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.reference_rules("assignee", false);
            input.rules(
                "assignee",
                &["required_without:claim", "prohibits:claim", "array:type,id"],
            );
            input.rules("claim", &["sometimes", "accepted"]);
            let input = input.finish()?;
            let mut handle = call.handle(&ticket);
            if input.flag("claim") == Some(true) {
                policy::assign(&call.viewer, &ticket, Some(&call.model())).await?;
                Box::pin(handle.claim()).await?;
            } else {
                let assignee = resolve(Kind::Assignables, input.reference("assignee")).await?;
                policy::assign(&call.viewer, &ticket, assignee.as_ref()).await?;
                Box::pin(handle.assign(assignee.unwrap_or_else(|| call.model()))).await?;
            }
            call.detailed(&ticket).await
        }
        .await,
    )
}

async fn assignee_destroy<U: ApiUser>(
    Params(reference): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::unassign(&call.viewer, &ticket).await?;
            Box::pin(call.handle(&ticket).unassign()).await?;
            call.detailed(&ticket).await
        }
        .await,
    )
}

// ---- conversation ----

async fn comments_index<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let max = format!("max:{}", TicketsConfig::current().max_per_page()?);
            let mut input = Input::of(&request);
            input.rules("internal", &["nullable", "boolean"]);
            input.rules("per_page", &["nullable", "integer", "min:1", &max]);
            input.rules("page", &["nullable", "integer", "min:1"]);
            let input = input.finish()?;
            let internal = input.flag("internal") == Some(true);
            if internal {
                policy::view_internal(&call.viewer, &ticket).await?;
            }
            let mut rows = Vec::new();
            for comment in Box::pin(call.handle(&ticket).thread(internal)).await? {
                rows.push(Box::pin(resources::comment(&comment, &ticket, &call.viewer)).await);
            }
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

fn message_rules(input: &mut Input) {
    input.rules("body", &["required", "string", "max:65535"]);
    input.rules("channel", &["nullable", "string", "max:32"]);
}

/// A posted message: its body, channel and attachments (the PHP `ConversationRequest`).
async fn message_data(request: &Request, input: &Input) -> Result<ReplyData, TicketsError> {
    let mut reply = ReplyData::new(input.string("body").unwrap_or_default());
    reply.channel = input.string("channel");
    reply.attachments = uploads(request, "attachments").await?;
    Ok(reply)
}

async fn replies_store<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            message_rules(&mut input);
            input.rules("transition", &["nullable", "string", "regex:/^[a-z][a-z0-9_]{0,63}$/"]);
            input.rules("reason", &["nullable", "string", "max:5000"]);
            input.rules("payload", &["nullable", "array"]);
            let input = input.finish()?;
            policy::reply(&call.viewer, &ticket).await?;
            let transition = input.string("transition");
            if let Some(name) = &transition {
                policy::transition(&call.viewer, &ticket, Some(name)).await?;
            }
            let reply = message_data(&request, &input).await?;
            let comment = Box::pin(
                call.handle(&ticket)
                    .reply(reply, transition.map(|name| transition_data(name, &input))),
            )
            .await?;
            created(&comment, &ticket, &call.viewer).await
        }
        .await,
    )
}

async fn created(comment: &Comment, ticket: &Ticket, viewer: &Viewer) -> Outcome {
    let ticket = find_ticket(&ticket.reference, true).await?;
    Ok(data(201, Box::pin(resources::comment(comment, &ticket, viewer)).await))
}

async fn notes_store<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            message_rules(&mut input);
            let input = input.finish()?;
            policy::note(&call.viewer, &ticket).await?;
            let note = message_data(&request, &input).await?;
            let comment = Box::pin(call.handle(&ticket).note(note)).await?;
            created(&comment, &ticket, &call.viewer).await
        }
        .await,
    )
}

/// The comment `id` of the ticket, as the viewer may see it (the PHP `CommentController::message`).
async fn message_of(ticket: &Ticket, id: &str, viewer: &Viewer) -> Result<Comment, TicketsError> {
    let missing = || TicketsError::CommentNotFound {
        comment: id.to_owned(),
        reference: ticket.reference.clone(),
    };
    let key = package_toolkit_for_rust_laravel::reference::parse_int_key(id).ok_or_else(missing)?;
    let comment = Box::pin(crate::tickets().for_ticket(ticket).thread(true))
        .await?
        .into_iter()
        .find(|comment| comment.id == key)
        .ok_or_else(missing)?;
    let approved = comment.status == comments_for_rust_laravel::CommentStatus::Approved;
    if !viewer.is_agent_on(ticket).await && (crate::support::comments::is_internal(&comment) || !approved) {
        return Err(missing());
    }
    Ok(comment)
}

async fn comments_update<U: ApiUser>(
    Params((reference, id)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            if !is_key(&id) {
                return Err(not_found());
            }
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.rules("body", &["required", "string", "max:65535"]);
            let input = input.finish()?;
            let comment = message_of(&ticket, &id, &call.viewer).await?;
            policy::update_comment(&call.viewer, &ticket, &comment).await?;
            let updated = Box::pin(
                call.handle(&ticket)
                    .edit_comment(&comment, input.string("body").unwrap_or_default()),
            )
            .await?;
            let ticket = find_ticket(&ticket.reference, true).await?;
            Ok(data(
                200,
                Box::pin(resources::comment(&updated, &ticket, &call.viewer)).await,
            ))
        }
        .await,
    )
}

async fn comments_destroy<U: ApiUser>(
    Params((reference, id)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            if !is_key(&id) {
                return Err(not_found());
            }
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let comment = message_of(&ticket, &id, &call.viewer).await?;
            policy::delete_comment(&call.viewer, &ticket, &comment).await?;
            Box::pin(call.handle(&ticket).delete_comment(&comment)).await?;
            Ok(no_content())
        }
        .await,
    )
}

// ---- field values ----

async fn field_values(ticket: &Ticket, viewer: &Viewer) -> Outcome {
    let fresh = find_ticket(&ticket.reference, true).await?;
    let agent = viewer.is_agent_on(&fresh).await;
    Ok(data(200, Box::pin(resources::field_values(&fresh, agent)).await?))
}

async fn fields_index<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            field_values(&ticket, &call.viewer).await
        }
        .await,
    )
}

async fn fields_update<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.rules("fields", &["present", "array"]);
            let input = input.finish()?;
            policy::update(&call.viewer, &ticket, &["fields"]).await?;
            Box::pin(call.handle(&ticket).fields().set_many(input.map("fields"))).await?;
            field_values(&ticket, &call.viewer).await
        }
        .await,
    )
}

// ---- watchers ----

async fn watcher_list(ticket: &Ticket, viewer: &Viewer, status: u16) -> Outcome {
    let agent = viewer.is_agent_on(ticket).await;
    let mut rows = Vec::new();
    for watch in Box::pin(crate::tickets().for_ticket(ticket).watchers().all()).await? {
        let person = Box::pin(resources::person(Some(&watch.watcher()), viewer, agent)).await;
        if !person.is_null() {
            rows.push(person);
        }
    }
    Ok(data(status, Value::Array(rows)))
}

async fn watchers_index<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::manage_watchers(&call.viewer, &ticket, None).await?;
            watcher_list(&ticket, &call.viewer, 200).await
        }
        .await,
    )
}

async fn watchers_store<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.reference_rules("watcher", true);
            let input = input.finish()?;
            let watcher = resolve(Kind::Watchables, input.reference("watcher"))
                .await?
                .ok_or(TicketsError::WatcherNoActor)?;
            policy::manage_watchers(&call.viewer, &ticket, Some(&watcher)).await?;
            Box::pin(call.handle(&ticket).watchers().add(watcher.clone())).await?;
            if !call.viewer.is_agent_on(&ticket).await {
                let person = Box::pin(resources::person(Some(&watcher), &call.viewer, false)).await;
                return Ok(data(201, json!([person])));
            }
            watcher_list(&ticket, &call.viewer, 201).await
        }
        .await,
    )
}

async fn watchers_destroy<U: ApiUser>(
    Params((reference, watcher)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let unknown = || TicketsError::UnknownAlias {
                kind: Kind::Watchables.as_str().to_owned(),
                alias: watcher.clone(),
                key: None,
            };
            let (alias, key) = watcher.split_once(':').ok_or_else(unknown)?;
            let target = resolve(Kind::Watchables, Some((alias.to_owned(), key.to_owned())))
                .await?
                .ok_or_else(unknown)?;
            policy::manage_watchers(&call.viewer, &ticket, Some(&target)).await?;
            Box::pin(call.handle(&ticket).watchers().remove(target)).await?;
            Ok(no_content())
        }
        .await,
    )
}

async fn watch<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(watching::<U>(&reference, &request, true).await)
}

async fn unwatch<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(watching::<U>(&reference, &request, false).await)
}

async fn watching<U: ApiUser>(reference: &str, request: &Request, on: bool) -> Outcome {
    let call = Call::new::<U>(request).await?;
    let ticket = call.ticket(reference, false).await?;
    policy::view(&call.viewer, &ticket).await?;
    policy::manage_watchers(&call.viewer, &ticket, Some(&call.model())).await?;
    let mut watchers = call.handle(&ticket).watchers();
    if on {
        Box::pin(watchers.watch()).await?;
    } else {
        Box::pin(watchers.unwatch()).await?;
    }
    Ok(no_content())
}

// ---- tags ----

async fn tags_sync<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            input.rules("tags", &["present", "array", "max:50"]);
            input.rules("tags.*", &["string", "max:64"]);
            let input = input.finish()?;
            policy::tag(&call.viewer, &ticket).await?;
            let mut tags = call.handle(&ticket).tags();
            Box::pin(tags.sync(input.strings("tags"))).await?;
            let rows: Vec<Value> = Box::pin(tags.all()).await?.iter().map(resources::tag).collect();
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

// ---- links ----

async fn link_list(ticket: &Ticket, viewer: &Viewer, status: u16) -> Outcome {
    let mut rows = Vec::new();
    for view in Box::pin(crate::tickets().for_ticket(ticket).links().all()).await? {
        rows.push(Box::pin(resources::link(&view, viewer)).await);
    }
    Ok(data(status, Value::Array(rows)))
}

async fn links_index<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::link(&call.viewer, &ticket).await?;
            link_list(&ticket, &call.viewer, 200).await
        }
        .await,
    )
}

async fn links_store<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            let max = format!("max:{REFERENCE_MAX}");
            input.rules("ticket", &["required", "string", &max]);
            let kinds = format!(
                "in:{}",
                LinkType::cases()
                    .iter()
                    .map(|kind| kind.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            );
            input.rules("type", &["required", "string", &kinds]);
            let input = input.finish()?;
            policy::link(&call.viewer, &ticket).await?;
            let other = call.ticket(&input.string("ticket").unwrap_or_default(), false).await?;
            policy::view(&call.viewer, &other).await?;
            policy::link(&call.viewer, &other).await?;
            let kind = input
                .string("type")
                .as_deref()
                .and_then(LinkType::try_from_value)
                .unwrap_or(LinkType::RelatesTo);
            Box::pin(call.handle(&ticket).links().add(&other, kind)).await?;
            link_list(&ticket, &call.viewer, 201).await
        }
        .await,
    )
}

async fn links_destroy<U: ApiUser>(
    Params((reference, link)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            if !is_key(&link) {
                return Err(not_found());
            }
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::link(&call.viewer, &ticket).await?;
            let missing = || TicketsError::RecordNotFound {
                record: "link",
                id: link.clone(),
                reference: ticket.reference.clone(),
            };
            let key = package_toolkit_for_rust_laravel::reference::parse_int_key(&link).ok_or_else(missing)?;
            let row = TicketLink::query()
                .filter(TicketLink::id.eq(key))
                .filter(TicketLink::ticket_id.eq(ticket.id) | TicketLink::related_ticket_id.eq(ticket.id))
                .first()
                .await?
                .ok_or_else(missing)?;
            let outgoing = row.ticket_id == ticket.id;
            let other_key = if outgoing { row.related_ticket_id } else { row.ticket_id };
            let other = Ticket::query()
                .filter(Ticket::kept())
                .find(other_key)
                .await?
                .ok_or_else(missing)?;
            policy::link(&call.viewer, &other).await?;
            let (from, to) = if outgoing { (&ticket, &other) } else { (&other, &ticket) };
            Box::pin(call.handle(from).links().remove(to, row.kind)).await?;
            Ok(no_content())
        }
        .await,
    )
}

// ---- merge ----

async fn merge<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let source = call.visible(&reference).await?;
            let mut input = Input::of(&request);
            let max = format!("max:{REFERENCE_MAX}");
            input.rules("target", &["required", "string", &max]);
            input.rules("reason", &["nullable", "string", "max:5000"]);
            let input = input.finish()?;
            policy::merge(&call.viewer, &source).await?;
            let target = call.ticket(&input.string("target").unwrap_or_default(), false).await?;
            policy::view(&call.viewer, &target).await?;
            policy::merge(&call.viewer, &target).await?;
            let result = Box::pin(call.handle(&source).merge_into(&target, input.string("reason"))).await?;
            let source = find_ticket(&result.source.reference, true).await?;
            let target = find_ticket(&result.target.reference, true).await?;
            Ok(json(
                200,
                json!({
                    "source": Box::pin(resources::ticket(&source, &call.viewer, false)).await?,
                    "target": Box::pin(resources::ticket(&target, &call.viewer, false)).await?,
                    "moved": {"comments": result.comments, "attachments": result.attachments},
                }),
            ))
        }
        .await,
    )
}

// ---- attachments ----

async fn attachments_index<U: ApiUser>(
    Params(reference): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let mut rows = Vec::new();
            for media in crate::support::attachments::all(&ticket).await? {
                rows.push(Box::pin(resources::attachment(&media, &call.viewer, &ticket)).await);
            }
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

async fn attachments_store<U: ApiUser>(
    Params(reference): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::update(&call.viewer, &ticket, &["attachments"]).await?;
            let file = uploads(&request, "file").await?.into_iter().next().ok_or_else(|| {
                TicketsError::invalid(
                    "file",
                    format!("The {} field is required.", crate::support::text::attribute("file")),
                )
            })?;
            let media = Box::pin(call.handle(&ticket).attachments().add(file)).await?;
            Ok(data(
                201,
                Box::pin(resources::attachment(&media, &call.viewer, &ticket)).await,
            ))
        }
        .await,
    )
}

async fn attachments_show<U: ApiUser>(
    Params((reference, uuid)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let media = crate::support::attachments::owned(&ticket, &uuid).await?;
            Ok(data(
                200,
                Box::pin(resources::attachment(&media, &call.viewer, &ticket)).await,
            ))
        }
        .await,
    )
}

async fn attachments_destroy<U: ApiUser>(
    Params((reference, uuid)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            policy::update(&call.viewer, &ticket, &["attachments"]).await?;
            let media = crate::support::attachments::owned(&ticket, &uuid).await?;
            Box::pin(call.handle(&ticket).attachments().remove(media.uuid.to_string())).await?;
            Ok(no_content())
        }
        .await,
    )
}

// ---- activity ----

async fn activity<U: ApiUser>(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let ticket = call.ticket(&reference, false).await?;
            policy::view(&call.viewer, &ticket).await?;
            let mut rows = Vec::new();
            if TicketsConfig::current().activity.0 {
                let internal = call.viewer.is_agent_on(&ticket).await;
                for entry in Box::pin(crate::tickets().for_ticket(&ticket).activity(internal)).await? {
                    rows.push(Box::pin(resources::activity(&entry, &ticket, &call.viewer)).await);
                }
            }
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

// ---- categories ----

fn scoped_rules(input: &mut Input) {
    input.rules("project", &["nullable", "string", "max:255"]);
    input.rules("category", &["nullable", "integer", "min:1"]);
}

/// The `?project=alias:key` of an admin list.
async fn scoped_project(input: &Input) -> Result<Option<ModelRef>, TicketsError> {
    let Some(value) = input.string("project") else {
        return Ok(None);
    };
    let (alias, key) = value.split_once(':').unwrap_or((value.as_str(), ""));
    resolve(Kind::Projects, Some((alias.to_owned(), key.to_owned()))).await
}

async fn category_of(id: &str) -> Result<TicketCategory, TicketsError> {
    let missing = || TicketsError::RecordNotFound {
        record: "category",
        id: id.to_owned(),
        reference: String::new(),
    };
    if !is_key(id) {
        return Err(not_found());
    }
    let key = package_toolkit_for_rust_laravel::reference::parse_int_key(id).ok_or_else(missing)?;
    crate::tickets().categories().find(key).await?.ok_or_else(missing)
}

async fn categories_index<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            scoped_rules(&mut input);
            let input = input.finish()?;
            policy::view_any(&call.viewer).await?;
            let project = scoped_project(&input).await?;
            let mut rows = Vec::new();
            for node in Box::pin(crate::tickets().categories().tree(project.as_ref())).await? {
                if call.viewer.is_agent() || node.category.is_active {
                    rows.push(Box::pin(resources::category_node(&node, &call.viewer)).await);
                }
            }
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

async fn categories_store<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("name", &["required", "translated"]);
            input.rules("description", &["nullable", "translated"]);
            input.rules("parent_id", &["nullable", "integer", "min:1"]);
            input.reference_rules("project", false);
            input.rules("position", &["nullable", "integer", "min:0"]);
            input.rules("is_active", &["nullable", "boolean"]);
            input.rules("default_priority", &["nullable", "string", "max:32"]);
            input.reference_rules("default_assignee", false);
            input.rules("default_due_in", &["nullable", "string", "max:32"]);
            let input = input.finish()?;
            policy::manage_categories(&call.viewer).await?;
            let mut category = CategoryData::new(input.text("name").unwrap_or_else(|| "".into()));
            category.description = input.text("description");
            category.parent = input.integer("parent_id");
            category.project = resolve(Kind::Projects, input.reference("project")).await?;
            category.position = input.integer("position").unwrap_or(0);
            category.active = input.flag("is_active").unwrap_or(true);
            category.default_priority = input.string("default_priority");
            category.default_assignee = resolve(Kind::Assignables, input.reference("default_assignee")).await?;
            category.default_due_in = input.string("default_due_in");
            let created = Box::pin(crate::tickets().categories().create(category)).await?;
            Ok(data(
                201,
                Box::pin(resources::category(&created, &call.viewer, None)).await,
            ))
        }
        .await,
    )
}

async fn categories_show<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            policy::view_any(&call.viewer).await?;
            let category = category_of(&id).await?;
            if !call.viewer.is_agent() && !category.is_active {
                return Err(TicketsError::RecordNotFound {
                    record: "category",
                    id,
                    reference: String::new(),
                });
            }
            Ok(data(
                200,
                Box::pin(resources::category(&category, &call.viewer, None)).await,
            ))
        }
        .await,
    )
}

async fn categories_update<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("name", &["sometimes", "required", "translated"]);
            input.rules("description", &["sometimes", "nullable", "translated"]);
            input.rules("position", &["sometimes", "required", "integer", "min:0"]);
            input.rules("is_active", &["sometimes", "required", "boolean"]);
            input.rules("default_priority", &["sometimes", "nullable", "string", "max:32"]);
            input.reference_rules("default_assignee", false);
            input.rules("default_assignee", &["sometimes", "nullable", "array:type,id"]);
            input.rules("default_due_in", &["sometimes", "nullable", "string", "max:32"]);
            let input = input.finish()?;
            policy::manage_categories(&call.viewer).await?;
            let category = category_of(&id).await?;
            let default_assignee = if input.sent("default_assignee") {
                Some(resolve(Kind::Assignables, input.reference("default_assignee")).await?)
            } else {
                None
            };
            let update = UpdateCategory {
                name: input
                    .sent("name")
                    .then(|| input.text("name").unwrap_or_else(|| "".into())),
                description: input.sent("description").then(|| input.text("description")),
                position: input.sent("position").then(|| input.integer("position").unwrap_or(0)),
                active: input
                    .sent("is_active")
                    .then(|| input.flag("is_active").unwrap_or(false)),
                default_priority: input.sent("default_priority").then(|| input.string("default_priority")),
                default_assignee,
                default_due_in: input.sent("default_due_in").then(|| input.string("default_due_in")),
            };
            let updated = Box::pin(crate::tickets().categories().update(&category, update)).await?;
            Ok(data(
                200,
                Box::pin(resources::category(&updated, &call.viewer, None)).await,
            ))
        }
        .await,
    )
}

async fn categories_move<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("parent_id", &["present", "nullable", "integer", "min:1"]);
            input.rules("position", &["nullable", "integer", "min:0"]);
            let input = input.finish()?;
            policy::manage_categories(&call.viewer).await?;
            let category = category_of(&id).await?;
            let moved = Box::pin(crate::tickets().categories().move_to(
                &category,
                input.integer("parent_id"),
                input.integer("position"),
            ))
            .await?;
            Ok(data(
                200,
                Box::pin(resources::category(&moved, &call.viewer, None)).await,
            ))
        }
        .await,
    )
}

async fn categories_destroy<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("reassign_to", &["nullable", "integer", "min:1"]);
            let input = input.finish()?;
            policy::manage_categories(&call.viewer).await?;
            let category = category_of(&id).await?;
            Box::pin(
                crate::tickets()
                    .categories()
                    .delete(&category, input.integer("reassign_to")),
            )
            .await?;
            Ok(no_content())
        }
        .await,
    )
}

// ---- fields ----

async fn field_of(id: &str) -> Result<TicketField, TicketsError> {
    let missing = || TicketsError::RecordNotFound {
        record: "field",
        id: id.to_owned(),
        reference: String::new(),
    };
    if !is_key(id) {
        return Err(not_found());
    }
    let key = package_toolkit_for_rust_laravel::reference::parse_int_key(id).ok_or_else(missing)?;
    crate::tickets().fields().find(key).await?.ok_or_else(missing)
}

fn field_types() -> String {
    format!(
        "in:{}",
        FieldType::cases()
            .iter()
            .map(|kind| kind.as_str())
            .collect::<Vec<_>>()
            .join(",")
    )
}

fn options(input: &Input) -> Vec<(String, crate::data::Text)> {
    input
        .map("options")
        .into_iter()
        .filter_map(|(value, label)| match label {
            Value::String(text) => Some((value, crate::data::Text::Plain(text))),
            Value::Object(map) => Some((
                value,
                crate::data::Text::Locales(
                    map.into_iter()
                        .filter_map(|(locale, text)| text.as_str().map(|text| (locale, text.to_owned())))
                        .collect(),
                ),
            )),
            _ => None,
        })
        .collect()
}

fn field_rules(input: &mut Input, update: bool) {
    let types = field_types();
    let some = |rules: &[&'static str]| -> Vec<&'static str> {
        if update {
            let mut all = vec!["sometimes"];
            all.extend_from_slice(rules);
            all
        } else {
            rules.to_vec()
        }
    };
    if update {
        input.rules("type", &["sometimes", "required", "string", &types]);
        input.rules("label", &["sometimes", "required", "translated"]);
        input.rules("help", &["sometimes", "nullable", "translated"]);
        input.rules("options", &["sometimes", "array", "max:200"]);
        input.rules("rules", &["sometimes", "array", "max:20"]);
        input.rules("default", &["sometimes", "nullable"]);
    } else {
        input.rules("key", &["required", "string", "max:64"]);
        input.rules("type", &["required", "string", &types]);
        input.rules("label", &["required", "translated"]);
        input.rules("help", &["nullable", "translated"]);
        input.rules("options", &["nullable", "array", "max:200"]);
        input.rules("rules", &["nullable", "array", "max:20"]);
        input.rules("default", &["nullable"]);
    }
    input.rules("options.*", &["required", "translated"]);
    input.rules("rules.*", &["string", "max:300"]);
    let flag: &[&str] = if update {
        &["required", "boolean"]
    } else {
        &["nullable", "boolean"]
    };
    for key in [
        "required",
        "encrypted",
        "requester_visible",
        "requester_editable",
        "is_active",
    ] {
        input.rules(key, &some(flag));
    }
    let position: &[&str] = if update {
        &["required", "integer", "min:0"]
    } else {
        &["nullable", "integer", "min:0"]
    };
    input.rules("position", &some(position));
}

async fn admin_fields_index<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            scoped_rules(&mut input);
            let input = input.finish()?;
            policy::view_any(&call.viewer).await?;
            let project = scoped_project(&input).await?;
            let mut query = TicketField::query()
                .filter(TicketField::kept())
                .order_by(TicketField::position.asc())
                .order_by(TicketField::id.asc());
            if let Some(category) = input.integer("category") {
                let node = crate::tickets().categories().find(category).await?.ok_or_else(|| {
                    TicketsError::RecordNotFound {
                        record: "category",
                        id: category.to_string(),
                        reference: String::new(),
                    }
                })?;
                let ids: Vec<i64> = Box::pin(crate::tickets().fields().for_category(&node, project.as_ref()))
                    .await?
                    .values()
                    .map(|field| field.id)
                    .collect();
                query = query.filter(TicketField::id.is_in(ids));
            } else {
                query = match &project {
                    Some(project) => query.filter(
                        TicketField::project_type.is_null()
                            | (TicketField::project_type.eq(project.kind.clone())
                                & TicketField::project_id.eq(crate::keys::host(&project.id))),
                    ),
                    None => query.filter(TicketField::project_type.is_null()),
                };
            }
            if !call.viewer.is_agent() {
                query = query
                    .filter(TicketField::is_active.eq(true))
                    .filter(TicketField::requester_visible.eq(true));
            }
            let rows: Vec<Value> = query
                .get()
                .await?
                .iter()
                .map(|field| resources::field(field, &call.viewer))
                .collect();
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

async fn admin_fields_store<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            field_rules(&mut input, false);
            input.reference_rules("project", false);
            input.rules("category_id", &["nullable", "integer", "min:1"]);
            let input = input.finish()?;
            policy::manage_fields(&call.viewer).await?;
            let kind = input
                .string("type")
                .as_deref()
                .and_then(FieldType::try_from_value)
                .unwrap_or(FieldType::Text);
            let mut field = FieldData::new(input.string("key").unwrap_or_default(), kind);
            field.label = input.text("label").unwrap_or_else(|| "".into());
            field.help = input.text("help");
            field.options = options(&input);
            field.rules = input.strings("rules");
            field.required = input.flag("required").unwrap_or(false);
            field.encrypted = input.flag("encrypted").unwrap_or(false);
            field.default = input.value("default").cloned();
            field.requester_visible = input.flag("requester_visible").unwrap_or(true);
            field.requester_editable = input.flag("requester_editable").unwrap_or(false);
            field.position = input.integer("position").unwrap_or(0);
            field.active = input.flag("is_active").unwrap_or(true);
            field.project = resolve(Kind::Projects, input.reference("project")).await?;
            field.category = input.integer("category_id");
            let defined = Box::pin(crate::tickets().fields().define(field)).await?;
            Ok(data(201, resources::field(&defined, &call.viewer)))
        }
        .await,
    )
}

async fn admin_fields_show<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            policy::view_any(&call.viewer).await?;
            let field = field_of(&id).await?;
            if !call.viewer.is_agent() && (!field.is_active || !field.requester_visible) {
                return Err(TicketsError::RecordNotFound {
                    record: "field",
                    id,
                    reference: String::new(),
                });
            }
            Ok(data(200, resources::field(&field, &call.viewer)))
        }
        .await,
    )
}

async fn admin_fields_update<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            field_rules(&mut input, true);
            let input = input.finish()?;
            policy::manage_fields(&call.viewer).await?;
            let field = field_of(&id).await?;
            let update = UpdateField {
                label: input
                    .sent("label")
                    .then(|| input.text("label").unwrap_or_else(|| "".into())),
                help: input.sent("help").then(|| input.text("help")),
                kind: input
                    .sent("type")
                    .then(|| input.string("type").as_deref().and_then(FieldType::try_from_value))
                    .flatten(),
                options: input.sent("options").then(|| options(&input)),
                rules: input.sent("rules").then(|| input.strings("rules")),
                required: input.sent("required").then(|| input.flag("required").unwrap_or(false)),
                encrypted: input
                    .sent("encrypted")
                    .then(|| input.flag("encrypted").unwrap_or(false)),
                default: input.sent("default").then(|| input.value("default").cloned()),
                requester_visible: input
                    .sent("requester_visible")
                    .then(|| input.flag("requester_visible").unwrap_or(false)),
                requester_editable: input
                    .sent("requester_editable")
                    .then(|| input.flag("requester_editable").unwrap_or(false)),
                position: input.sent("position").then(|| input.integer("position").unwrap_or(0)),
                active: input
                    .sent("is_active")
                    .then(|| input.flag("is_active").unwrap_or(false)),
            };
            let updated = Box::pin(crate::tickets().fields().update(&field, update)).await?;
            Ok(data(200, resources::field(&updated, &call.viewer)))
        }
        .await,
    )
}

async fn admin_fields_destroy<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            policy::manage_fields(&call.viewer).await?;
            let field = field_of(&id).await?;
            Box::pin(crate::tickets().fields().delete(&field)).await?;
            Ok(no_content())
        }
        .await,
    )
}

// ---- tags (admin) ----

async fn tag_of(id: &str) -> Result<TicketTag, TicketsError> {
    let missing = || TicketsError::RecordNotFound {
        record: "tag",
        id: id.to_owned(),
        reference: String::new(),
    };
    if !is_key(id) {
        return Err(not_found());
    }
    let key = package_toolkit_for_rust_laravel::reference::parse_int_key(id).ok_or_else(missing)?;
    crate::tickets().tags().find(key).await?.ok_or_else(missing)
}

async fn admin_tags_index<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            scoped_rules(&mut input);
            let input = input.finish()?;
            policy::view_tags(&call.viewer).await?;
            let project = scoped_project(&input).await?;
            let rows: Vec<Value> = Box::pin(crate::tickets().tags().all(project.as_ref()))
                .await?
                .iter()
                .map(resources::tag)
                .collect();
            Ok(data(200, Value::Array(rows)))
        }
        .await,
    )
}

async fn admin_tags_store<U: ApiUser>(request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("name", &["required", "string", "max:64"]);
            input.rules("color", &["nullable", "string", "max:7"]);
            input.reference_rules("project", false);
            let input = input.finish()?;
            policy::manage_tags(&call.viewer).await?;
            let tag = TagData {
                name: input.string("name").unwrap_or_default(),
                color: input.string("color"),
                project: resolve(Kind::Projects, input.reference("project")).await?,
            };
            let created = Box::pin(crate::tickets().tags().create(tag)).await?;
            Ok(data(201, resources::tag(&created)))
        }
        .await,
    )
}

async fn admin_tags_update<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            let mut input = Input::of(&request);
            input.rules("name", &["sometimes", "required", "string", "max:64"]);
            input.rules("color", &["sometimes", "nullable", "string", "max:7"]);
            let input = input.finish()?;
            policy::manage_tags(&call.viewer).await?;
            let tag = tag_of(&id).await?;
            let update = UpdateTag {
                name: input.sent("name").then(|| input.string("name").unwrap_or_default()),
                color: input.sent("color").then(|| input.string("color")),
            };
            let updated = Box::pin(crate::tickets().tags().update(&tag, update)).await?;
            Ok(data(200, resources::tag(&updated)))
        }
        .await,
    )
}

async fn admin_tags_destroy<U: ApiUser>(Params(id): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let call = Call::new::<U>(&request).await?;
            policy::manage_tags(&call.viewer).await?;
            let tag = tag_of(&id).await?;
            Box::pin(crate::tickets().tags().delete(&tag)).await?;
            Ok(no_content())
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_parameters_follow_the_php_patterns() {
        assert!(is_reference("TCK-12") && is_reference("A1-1"));
        assert!(!is_reference("tck-1") && !is_reference("TCK-") && !is_reference("ABCDEFGHIJK-1"));
        assert!(is_transition_name("start") && !is_transition_name("Start") && !is_transition_name(""));
        assert!(is_key("5") && !is_key("05") && !is_key("+5") && !is_key(" 5") && !is_key("5a"));
    }
}
