//! The guest routes (the PHP `GuestTicketController` behind `EnsureGuestTicketAccess`): a guest
//! opens its ticket with a signed link, reads the conversation, replies, runs a requester
//! transition and downloads public attachments. A link that is invalid, expired, revoked
//! (`guest_access_version` moved on) or not the guest's answers `403 guest_link_invalid`.

use laravel::http::middleware::Throttle;
use laravel::http::{IntoResponse, Middleware, Next, Request, Response};
use laravel::routing::{Params, Router};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use serde_json::{Map, Value, json};

use super::input::{Input, query_values};
use super::{available, find_ticket, json as body, respond, transition_data};
use crate::config::TicketsConfig;
use crate::enums::StatusCategory;
use crate::error::TicketsError;
use crate::models::{Ticket, TicketGuest};
use crate::resources::{self, Viewer};
use crate::support::attachments;

/// The guest throttle (`tickets-guest`), keyed by IP and ticket as in PHP, read per request.
#[derive(Debug, Clone, Copy)]
struct GuestThrottle;

impl Middleware for GuestThrottle {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let limit = TicketsConfig::current().guest_rate_limit().unwrap_or(30);
        let ticket = request
            .path()
            .split_once("/tickets/guest/")
            .map_or("", |(_, rest)| rest.split('/').next().unwrap_or_default())
            .to_owned();
        Throttle::per_minute(limit.max(1))
            .bucket("tickets-guest")
            .by(format!("{}|{ticket}", request.ip()))
            .handle(request, next)
            .await
    }
}

/// Registers the guest routes under `tickets/guest/{ticket}`.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(GuestThrottle).group(|route| {
        route.get("/tickets/guest/{ticket}", show);
        route.post("/tickets/guest/{ticket}/replies", reply);
        route.post("/tickets/guest/{ticket}/transitions/{transition}", transition);
        route.get("/tickets/guest/{ticket}/attachments/{media}", attachment);
    });
}

/// A guest's verified link: the ticket, the guest and when the link expires.
struct Link {
    ticket: Ticket,
    guest: TicketGuest,
    expires: Timestamp,
    version: i64,
}

impl Link {
    fn viewer(&self) -> Viewer {
        let mut viewer = Viewer::guest(&self.guest);
        viewer.guest_link = Some(crate::resources::GuestLink {
            version: self.version,
            expires: self.expires,
        });
        viewer
    }

    fn sign(&self, handler: Route, extra: Vec<(String, String)>) -> Result<String, TicketsError> {
        let mut parameters = vec![("ticket".to_owned(), self.ticket.reference.clone())];
        parameters.extend(extra);
        parameters.push(("guest".to_owned(), self.guest.id.to_string()));
        parameters.push(("v".to_owned(), self.version.to_string()));
        let url = match handler {
            Route::Show => laravel::url::temporary_signed_route(show, self.expires, parameters),
            Route::Reply => laravel::url::temporary_signed_route(reply, self.expires, parameters),
            Route::Transition => laravel::url::temporary_signed_route(transition, self.expires, parameters),
            Route::Attachment => laravel::url::temporary_signed_route(attachment, self.expires, parameters),
        };
        Ok(url?)
    }
}

#[derive(Clone, Copy)]
enum Route {
    Show,
    Reply,
    Transition,
    Attachment,
}

fn invalid() -> TicketsError {
    TicketsError::GuestAccessDenied {
        key_message: "guest.link_invalid",
        reference: String::new(),
    }
}

/// The guest id of a link, canonical only (`"5"`; never `"05"` or `"+5"`).
fn guest_key(text: &str) -> Option<crate::keys::TicketId> {
    crate::keys::ticket_text(text)
}

/// The verified link of the request (the PHP `EnsureGuestTicketAccess::links`).
async fn link(request: &Request, reference: &str) -> Result<Link, TicketsError> {
    let query = query_values(request.uri().query().unwrap_or_default());
    let text = |key: &str| query.get(key).and_then(Value::as_str).map(str::to_owned);
    let (Some(guest), Some(version), Some(expires)) = (text("guest"), text("v"), text("expires")) else {
        return Err(invalid());
    };
    if expires.is_empty() || !expires.bytes().all(|byte| byte.is_ascii_digit()) || !request.has_valid_signature() {
        return Err(invalid());
    }
    let ticket = find_ticket(reference, false).await.map_err(|_| invalid())?;
    if ticket.guest_access_version.to_string() != version {
        return Err(invalid());
    }
    let guest_id = guest_key(&guest).ok_or_else(invalid)?;
    if !crate::support::guests::is_recipient(&ticket, guest_id).await? {
        return Err(invalid());
    }
    let guest = TicketGuest::query()
        .filter(TicketGuest::kept())
        .find(guest_id)
        .await?
        .ok_or_else(invalid)?;
    let seconds: i64 = expires.parse().map_err(|_| invalid())?;
    let expires = Timestamp::from_second(seconds).map_err(|_| invalid())?;
    Ok(Link {
        version: ticket.guest_access_version,
        ticket,
        guest,
        expires,
    })
}

fn guest_ref(guest: &TicketGuest) -> ModelRef {
    ModelRef::of(guest)
}

/// The ticket as its guest sees it: the ticket, its public messages and the signed links.
async fn view(link: &Link, status: u16) -> Result<Response, TicketsError> {
    let ticket = find_ticket(&link.ticket.reference, true).await?;
    let link = Link {
        ticket,
        guest: link.guest.clone(),
        expires: link.expires,
        version: link.version,
    };
    let viewer = link.viewer();
    let thread = Box::pin(crate::tickets().for_ticket(&link.ticket).thread(false)).await?;
    let mut transitions = Map::new();
    for listed in available(&link.ticket, &viewer, Some(&guest_ref(&link.guest))).await? {
        let name = listed["name"].as_str().unwrap_or_default().to_owned();
        let url = link.sign(Route::Transition, vec![("transition".to_owned(), name.clone())])?;
        transitions.insert(name, json!(url));
    }
    let mut files = attachments::all(&link.ticket).await?;
    for comment in &thread {
        files.extend(attachments::of_comment(comment).await?);
    }
    let mut downloads = Map::new();
    for file in &files {
        let uuid = file.uuid.to_string();
        let url = link.sign(Route::Attachment, vec![("media".to_owned(), uuid.clone())])?;
        downloads.insert(uuid, json!(url));
    }
    let mut messages = Vec::new();
    for comment in &thread {
        messages.push(Box::pin(resources::comment(comment, &link.ticket, &viewer)).await);
    }
    let closed = link.ticket.status_category() == Some(StatusCategory::Closed);
    Ok(body(
        status,
        json!({
            "data": Box::pin(resources::ticket(&link.ticket, &viewer, true)).await?,
            "messages": messages,
            "links": {
                "self": link.sign(Route::Show, Vec::new())?,
                "reply": if closed { Value::Null } else { json!(link.sign(Route::Reply, Vec::new())?) },
                "transitions": transitions,
                "attachments": downloads,
            },
        }),
    ))
}

/// `GET {prefix}/tickets/guest/{ticket}`: the ticket as its guest sees it.
///
/// # Errors
///
/// `403` for a link that is invalid, expired or revoked.
pub async fn show(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let link = link(&request, &reference).await?;
            view(&link, 200).await
        }
        .await,
    )
}

/// `POST {prefix}/tickets/guest/{ticket}/replies`: the guest replies.
///
/// # Errors
///
/// `403` for a bad link, `422` for invalid input, `409` on a closed ticket.
pub async fn reply(Params(reference): Params<String>, request: Request) -> laravel::Result<Response> {
    respond(
        async {
            let link = link(&request, &reference).await?;
            let mut input = Input::of(&request);
            super::message_rules(&mut input);
            let input = input.finish()?;
            let message = super::message_data(&request, &input).await?;
            Box::pin(
                crate::tickets()
                    .for_ticket(&link.ticket)
                    .by(Some(guest_ref(&link.guest)))
                    .reply(message, None),
            )
            .await?;
            view(&link, 201).await
        }
        .await,
    )
}

/// `POST {prefix}/tickets/guest/{ticket}/transitions/{transition}`: the guest runs a requester
/// transition.
///
/// # Errors
///
/// `403` for a bad link or a transition the requester side may not run.
pub async fn transition(
    Params((reference, name)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let link = link(&request, &reference).await?;
            let mut input = Input::of(&request);
            input.rules("reason", &["nullable", "string", "max:5000"]);
            input.rules("payload", &["nullable", "array"]);
            let input = input.finish()?;
            let guest = guest_ref(&link.guest);
            if !super::rules::requester_may(&guest, &link.ticket, Some(&name)).await {
                return Err(TicketsError::AccessDenied {
                    key_message: "conversation.not_a_participant",
                    reference: link.ticket.reference.clone(),
                });
            }
            Box::pin(
                crate::tickets()
                    .for_ticket(&link.ticket)
                    .by(Some(guest))
                    .transition(transition_data(name.clone(), &input)),
            )
            .await?;
            view(&link, 200).await
        }
        .await,
    )
}

/// The signed guest URL of the attachment `uuid` of `ticket`, for the guest `viewer`.
///
/// # Errors
///
/// A link that can't be signed (no guest routes, no app key).
pub(crate) fn attachment_url(ticket: &Ticket, viewer: &Viewer, uuid: &str) -> laravel::Result<String> {
    // A guest on a link: its own version and expiry, so no attachment URL outlives the link.
    let (version, expires) = match &viewer.guest_link {
        Some(link) => (link.version, link.expires),
        None => (
            ticket.guest_access_version,
            TicketsConfig::current()
                .link_expiry(crate::support::dates::now())
                .map_err(|error| laravel::Error::msg(error.to_string()))?,
        ),
    };
    laravel::url::temporary_signed_route(
        attachment,
        expires,
        vec![
            ("ticket".to_owned(), ticket.reference.clone()),
            ("media".to_owned(), uuid.to_owned()),
            (
                "guest".to_owned(),
                crate::keys::ticket(&viewer.model.id)
                    .unwrap_or_else(crate::keys::zero_ticket)
                    .to_string(),
            ),
            ("v".to_owned(), version.to_string()),
        ],
    )
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(index, c)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// `GET {prefix}/tickets/guest/{ticket}/attachments/{media}`: a public attachment of the ticket,
/// as a download.
///
/// # Errors
///
/// `403` for a bad link, `404` for a file that isn't a public attachment of the ticket.
pub async fn attachment(
    Params((reference, uuid)): Params<(String, String)>,
    request: Request,
) -> laravel::Result<Response> {
    respond(
        async {
            let link = link(&request, &reference).await?;
            let missing = || TicketsError::AttachmentNotFound {
                media: uuid.clone(),
                reference: link.ticket.reference.clone(),
            };
            if !is_uuid(&uuid) {
                return Err(missing());
            }
            let mut public = attachments::all(&link.ticket).await?;
            for comment in Box::pin(crate::tickets().for_ticket(&link.ticket).thread(false)).await? {
                public.extend(attachments::of_comment(&comment).await?);
            }
            let media = public
                .into_iter()
                .find(|media| media.uuid.to_string() == uuid)
                .ok_or_else(missing)?;
            let file = laravel::storage::disk(&media.disk)?
                .download(&media.original_path())?
                .name(media.file_name.clone());
            Ok(file.into_response())
        }
        .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_follow_the_route_pattern() {
        assert!(is_uuid("0190a6e2-7c3b-7f00-8000-000000000001"));
        assert!(!is_uuid("0190a6e2_7c3b-7f00-8000-000000000001") && !is_uuid("x"));
    }

    #[cfg(not(any(feature = "uuid-ids", feature = "ulid-ids")))]
    #[test]
    fn a_link_names_its_guest_canonically() {
        assert_eq!(guest_key("5"), Some(5));
        for spelling in ["05", "+5", " 5", "-5", ""] {
            assert_eq!(guest_key(spelling), None, "{spelling}");
        }
    }

    #[cfg(any(feature = "uuid-ids", feature = "ulid-ids"))]
    #[test]
    fn a_link_names_its_guest_by_its_string_key() {
        let key = if cfg!(feature = "ulid-ids") {
            "01HZY3M5Q8V2N4K6R9T0W1X2Y3"
        } else {
            "0193b6a2-6f1e-7c3a-9d2b-4c5e6f708192"
        };
        // A ULID prints lower case, as PHP's `HasUlids` stores it.
        assert_eq!(guest_key(key).map(|id| id.to_string()), Some(key.to_lowercase()));
        for spelling in ["5", "", " x"] {
            assert_eq!(guest_key(spelling), None, "{spelling}");
        }
    }
}
