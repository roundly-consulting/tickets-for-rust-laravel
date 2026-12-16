//! Ticket notifications (the PHP `SendTicketNotifications`, `RecipientResolver`,
//! `TicketNotification` and its ten subclasses).
//!
//! The package's events reach the listeners after their change commits. Each event picks its
//! recipients ([`recipients`]); one [`DeliverTicketNotification`] job per recipient is queued
//! (on `TICKETS_NOTIFICATIONS_QUEUE`). The worker checks again that the recipient may still
//! see what it tells (the PHP `shouldSend`), renders it in the current locale and hands it to
//! the bound [`TicketNotifier`]; the default mails it.

use std::sync::Arc;

use comments_for_rust_laravel::{Comment, CommentStatus};
use laravel::mail::{Mailable, Message};
use laravel::model::Model;
use laravel::queue::{Queueable, job};
use laravel::time::Timestamp;
use package_toolkit_for_rust_laravel::async_trait;
use package_toolkit_for_rust_laravel::reference::ModelRef;
use package_toolkit_for_rust_laravel::translation;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::NAMESPACE;
use crate::config::TicketsConfig;
use crate::enums::{AuthorRole, NotificationType, StatusCategory};
use crate::error::TicketsError;
use crate::models::{Ticket, TicketGuest, TicketWatcher};
use crate::parties;
use crate::priorities::Priorities;
use crate::support::{comments, dates, mail_text, visibility};

/// A resolved ticket was told (`status_changed`).
pub const RESOLVED: &str = "resolved";
/// A closed ticket was told (`status_changed`).
pub const CLOSED: &str = "closed";
/// A reopened ticket was told (`status_changed`).
pub const REOPENED: &str = "reopened";

/// What a notification carries beyond its type and ticket (the PHP constructor arguments).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationDetail {
    /// The new assignee (`assigned`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee: Option<ModelRef>,
    /// The message (`replied`, `requester_replied`, `note_added`, `mentioned`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comment: Option<i64>,
    /// `resolved`, `closed` or `reopened` (`status_changed`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// The due date told (`overdue`, `due_soon`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due_at: Option<Timestamp>,
    /// The merge target (`merged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<crate::keys::TicketId>,
}

/// One notification, rendered for one recipient. Its `Debug` output leaves out the mail address
/// and the button's URL (a guest's is a signed link).
#[derive(Clone, PartialEq, Serialize)]
pub struct TicketNotification {
    /// The type.
    pub kind: NotificationType,
    /// The recipient.
    pub recipient: ModelRef,
    /// The recipient's mail address (none: no mail).
    pub email: Option<String>,
    /// The mail subject.
    pub subject: String,
    /// The greeting.
    pub greeting: String,
    /// The lines, user-written text escaped for Markdown.
    pub lines: Vec<String>,
    /// The button: its text and URL.
    pub action: Option<(String, String)>,
    /// The database payload (the PHP `toArray()`): type, ticket, subject and what the type adds.
    pub payload: Map<String, Value>,
}

impl std::fmt::Debug for TicketNotification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TicketNotification")
            .field("kind", &self.kind)
            .field("recipient", &self.recipient)
            .field("email", &self.email.as_ref().map(|_| "[redacted]"))
            .field("subject", &self.subject)
            .field("greeting", &self.greeting)
            .field("lines", &self.lines)
            .field("action", &self.action.as_ref().map(|(text, _)| (text, "[redacted]")))
            .field("payload", &self.payload)
            .finish()
    }
}

impl TicketNotification {
    /// The plain-text body: the lines without their Markdown escapes.
    #[must_use]
    pub fn text(&self) -> String {
        let mut lines = vec![mail_text::unescape(&self.greeting)];
        lines.extend(self.lines.iter().map(|line| mail_text::unescape(line)));
        if let Some((text, url)) = &self.action {
            lines.push(format!("{}: {url}", mail_text::unescape(text)));
        }
        lines.join("\n\n")
    }
}

impl Mailable for TicketNotification {
    fn build(&self) -> laravel::Result<Message> {
        Ok(Message::new().subject(self.subject.clone()).text(self.text()))
    }
}

/// Delivers a rendered notification (the PHP notification channels). Bind yours with
/// `app.swap_as(Arc::new(Mine) as Arc<dyn TicketNotifier>)` to send through another channel
/// or store the `payload` (the PHP `database` channel); the default mails it.
#[async_trait]
pub trait TicketNotifier: Send + Sync {
    /// Sends `notification` on `channels` (`TICKETS_NOTIFICATIONS_CHANNELS`).
    ///
    /// # Errors
    ///
    /// A failed send.
    async fn deliver(&self, notification: &TicketNotification, channels: &[String]) -> Result<(), TicketsError>;
}

/// The default notifier: mail to the recipient's address on the `mail` channel; other
/// channels need a notifier of the host's.
#[derive(Debug, Clone, Copy, Default)]
pub struct MailTicketNotifier;

#[async_trait]
impl TicketNotifier for MailTicketNotifier {
    async fn deliver(&self, notification: &TicketNotification, channels: &[String]) -> Result<(), TicketsError> {
        if channels.iter().any(|channel| channel == "mail")
            && let Some(email) = &notification.email
        {
            laravel::mail::to(email.as_str()).send(notification.clone()).await?;
        }
        Ok(())
    }
}

async fn notifier() -> Arc<dyn TicketNotifier> {
    match package_toolkit_for_rust_laravel::app::resolve::<dyn TicketNotifier>().await {
        Ok(bound) => Arc::from(bound),
        Err(_) => Arc::new(MailTicketNotifier),
    }
}

fn line(key: &str, replace: &[(&str, &str)]) -> String {
    let full = format!("{NAMESPACE}::notifications.{key}");
    let text = translation::trans_with(&full, replace);
    if text == full { key.to_owned() } else { text }
}

const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const SK_MONTHS: [&str; 12] = [
    "januára",
    "februára",
    "marca",
    "apríla",
    "mája",
    "júna",
    "júla",
    "augusta",
    "septembra",
    "októbra",
    "novembra",
    "decembra",
];

/// A due date as the mails print it: Carbon's `LL LT` in the current locale, in UTC (Laravel
/// Rust has no app time zone).
#[must_use]
pub fn due_text(at: Timestamp) -> String {
    let local = at.to_zoned_datetime(laravel::time::tz::TimeZone::UTC);
    let month = usize::try_from(local.month() - 1).unwrap_or(0);
    if package_toolkit_for_rust_laravel::locale::current().starts_with("sk") {
        return format!(
            "{:02}. {} {} {:02}:{:02}",
            local.day(),
            SK_MONTHS.get(month).unwrap_or(&""),
            local.year(),
            local.hour(),
            local.minute()
        );
    }
    let hour = match local.hour() % 12 {
        0 => 12,
        hour => hour,
    };
    let meridiem = if local.hour() < 12 { "AM" } else { "PM" };
    format!(
        "{} {}, {} {hour}:{:02} {meridiem}",
        EN_MONTHS.get(month).unwrap_or(&""),
        local.day(),
        local.year(),
        local.minute()
    )
}

// Recipients ----------------------------------------------------------------------------------

fn key(reference: &ModelRef) -> (String, Value) {
    (reference.kind.clone(), crate::keys::ref_json(&reference.id))
}

fn same(left: &ModelRef, right: &ModelRef) -> bool {
    key(left) == key(right)
}

fn guest_morph() -> &'static str {
    <TicketGuest as Model>::META.morph
}

/// Visibility-checks, deduplicates and filters the candidates (the PHP
/// `RecipientResolver::resolve`): no recipient gets what they cannot see, the one who acted
/// only with `TICKETS_NOTIFY_ACTOR`, guests only with `TICKETS_NOTIFY_GUESTS`.
async fn resolve(
    ticket: &Ticket,
    candidates: Vec<ModelRef>,
    internal: bool,
    actor: Option<&ModelRef>,
) -> Vec<ModelRef> {
    let config = TicketsConfig::current();
    let mut recipients: Vec<ModelRef> = Vec::new();
    for candidate in candidates {
        if recipients.iter().any(|kept| same(kept, &candidate))
            || actor.is_some_and(|actor| !config.notify_actor.0 && same(&candidate, actor))
            || (candidate.kind == guest_morph() && !config.notify_guests.0)
        {
            continue;
        }
        let sees = if internal {
            Box::pin(visibility::is_agent_for(Some(&candidate), ticket)).await
        } else {
            Box::pin(visibility::can_view(Some(&candidate), ticket)).await
        };
        if sees {
            recipients.push(candidate);
        }
    }
    recipients
}

/// The requester, unless its row is gone or trashed (PHP's `morphTo` reads `null`).
async fn requester(ticket: &Ticket) -> Vec<ModelRef> {
    let requester = ticket.requester();
    if Box::pin(parties::is_gone(&requester)).await {
        return Vec::new();
    }
    vec![requester]
}

async fn named_by(assignee: &ModelRef) -> Vec<ModelRef> {
    Box::pin(parties::notifiables(assignee)).await.unwrap_or_default()
}

async fn assignee(ticket: &Ticket) -> Vec<ModelRef> {
    match ticket.assignee() {
        Some(assignee) => Box::pin(named_by(&assignee)).await,
        None => Vec::new(),
    }
}

async fn watchers(ticket: &Ticket, agents: Option<bool>) -> Vec<ModelRef> {
    let rows = TicketWatcher::query()
        .filter(TicketWatcher::ticket_id.eq(ticket.id))
        .order_by(TicketWatcher::id.asc())
        .get()
        .await
        .unwrap_or_default();
    let mut found = Vec::new();
    for row in rows {
        let watcher = ModelRef::new(row.watcher_type, row.watcher_id);
        if Box::pin(parties::load(&watcher)).await.ok().flatten().is_none() && watcher.kind != guest_morph() {
            continue;
        }
        if let Some(agents) = agents
            && Box::pin(visibility::is_agent_for(Some(&watcher), ticket)).await != agents
        {
            continue;
        }
        found.push(watcher);
    }
    found
}

/// The notification type a reply by `role` goes out as.
#[must_use]
pub const fn reply_type(role: AuthorRole) -> NotificationType {
    match role {
        AuthorRole::Agent | AuthorRole::System => NotificationType::Replied,
        _ => NotificationType::RequesterReplied,
    }
}

/// Who a notification goes to (the PHP `RecipientResolver`).
pub mod recipients {
    use super::{
        AuthorRole, Comment, ModelRef, NotificationType, Ticket, TicketsConfig, assignee, comments, named_by,
        reply_type, requester, resolve, same, watchers,
    };

    /// The requester, for the receipt of a ticket they filed.
    pub async fn created(ticket: &Ticket) -> Vec<ModelRef> {
        resolve(ticket, Box::pin(requester(ticket)).await, false, None).await
    }

    /// Whoever the new assignee names.
    pub async fn assigned(ticket: &Ticket, new: &ModelRef, actor: Option<&ModelRef>) -> Vec<ModelRef> {
        resolve(ticket, Box::pin(named_by(new)).await, false, actor).await
    }

    /// A public reply: the help desk's reaches the requester and the non-agent watchers; the
    /// requester side's reaches the assignee and the agents watching.
    pub async fn replied(ticket: &Ticket, role: AuthorRole, actor: Option<&ModelRef>) -> Vec<ModelRef> {
        let candidates = if matches!(role, AuthorRole::Agent | AuthorRole::System) {
            let mut list = Box::pin(requester(ticket)).await;
            list.extend(Box::pin(watchers(ticket, Some(false))).await);
            list
        } else {
            let mut list = Box::pin(assignee(ticket)).await;
            list.extend(Box::pin(watchers(ticket, Some(true))).await);
            list
        };
        resolve(ticket, candidates, false, actor).await
    }

    /// An internal note: the assignee and the agents watching, agents only.
    pub async fn note_added(ticket: &Ticket, actor: Option<&ModelRef>) -> Vec<ModelRef> {
        let mut candidates = Box::pin(assignee(ticket)).await;
        candidates.extend(Box::pin(watchers(ticket, Some(true))).await);
        resolve(ticket, candidates, true, actor).await
    }

    /// The mentioned person, unless the message's own notification already reaches them.
    pub async fn mentioned(ticket: &Ticket, comment: &Comment, mentioned: &ModelRef) -> Vec<ModelRef> {
        let internal = comments::is_internal(comment);
        let author = comment
            .actor_type
            .clone()
            .zip(comment.actor_id)
            .map(|(kind, id)| ModelRef::new(kind, id));
        let found = resolve(ticket, vec![mentioned.clone()], internal, author.as_ref()).await;
        if found.is_empty() {
            return found;
        }
        let config = TicketsConfig::current();
        let role = comments::role(comment).unwrap_or(AuthorRole::System);
        let told = if internal {
            if config.notification_on(NotificationType::NoteAdded) {
                Box::pin(note_added(ticket, author.as_ref())).await
            } else {
                Vec::new()
            }
        } else if config.notification_on(reply_type(role)) {
            Box::pin(replied(ticket, role, author.as_ref())).await
        } else {
            Vec::new()
        };
        if told.iter().any(|recipient| same(recipient, mentioned)) {
            Vec::new()
        } else {
            found
        }
    }

    /// Resolved, closed or reopened: the requester and every watcher.
    pub async fn status_changed(ticket: &Ticket, actor: Option<&ModelRef>) -> Vec<ModelRef> {
        let mut candidates = Box::pin(requester(ticket)).await;
        candidates.extend(Box::pin(watchers(ticket, None)).await);
        resolve(ticket, candidates, false, actor).await
    }

    /// Overdue or due soon: whoever the assignee names.
    pub async fn due(ticket: &Ticket) -> Vec<ModelRef> {
        resolve(ticket, Box::pin(assignee(ticket)).await, false, None).await
    }

    /// A merge: the source's requester.
    pub async fn merged(source: &Ticket, actor: Option<&ModelRef>) -> Vec<ModelRef> {
        resolve(source, Box::pin(requester(source)).await, false, actor).await
    }
}

// Sending -------------------------------------------------------------------------------------

/// Queues `kind` about `ticket` to each recipient (the PHP `SendTicketNotifications::send`).
/// A failure is reported, never returned: the change it tells about has already committed.
pub(crate) async fn send(
    kind: NotificationType,
    ticket: &Ticket,
    recipients: Vec<ModelRef>,
    detail: NotificationDetail,
) {
    let config = TicketsConfig::current();
    if !config.notifications.0 || ticket.deleted_at.is_some() || !config.notification_on(kind) || recipients.is_empty()
    {
        return;
    }
    let queue = config.notification_queue();
    for recipient in recipients {
        let job = DeliverTicketNotification {
            kind,
            ticket_id: ticket.id,
            recipient: recipient.clone(),
            detail: detail.clone(),
        };
        let pending = job.dispatch();
        let outcome = match &queue {
            Some(queue) => pending.on_queue(queue.clone()).await,
            None => pending.await,
        };
        if let Err(error) = outcome {
            laravel::report(error);
        }
    }
}

/// Sends one notification to one recipient (the PHP queued `TicketNotification`). It carries
/// keys; the worker loads them fresh.
#[derive(Debug, Clone, Queueable)]
pub struct DeliverTicketNotification {
    /// The type.
    pub kind: NotificationType,
    /// The ticket.
    pub ticket_id: crate::keys::TicketId,
    /// The recipient.
    pub recipient: ModelRef,
    /// What the type carries.
    pub detail: NotificationDetail,
}

#[job]
impl DeliverTicketNotification {
    async fn handle(self) -> laravel::Result<()> {
        let Some(notification) = Box::pin(render(&self)).await? else {
            return Ok(());
        };
        let channels = TicketsConfig::current().notification_channels();
        Ok(Box::pin(notifier()).await.deliver(&notification, &channels).await?)
    }
}

fn internal(kind: NotificationType, comment: Option<&Comment>) -> bool {
    match kind {
        NotificationType::NoteAdded => true,
        NotificationType::Mentioned => comment.is_some_and(comments::is_internal),
        _ => false,
    }
}

/// Whether the notification still applies to the recipient (the PHP `shouldSend`).
async fn should_send(
    kind: NotificationType,
    ticket: &Ticket,
    comment: Option<&Comment>,
    detail: &NotificationDetail,
    recipient: &ModelRef,
) -> bool {
    if ticket.deleted_at.is_some() {
        return false;
    }
    if let Some(comment) = comment
        && (comment.deleted_at.is_some()
            || comment.status != CommentStatus::Approved
            || !comments::belongs_to(comment, ticket)
            || (!internal(kind, Some(comment)) && comments::is_internal(comment)))
    {
        return false;
    }
    if matches!(kind, NotificationType::Overdue | NotificationType::DueSoon)
        && (ticket.due_at != detail.due_at
            || !ticket
                .status_category()
                .is_some_and(|category| StatusCategory::unresolved().contains(&category)))
    {
        return false;
    }
    if internal(kind, comment) {
        Box::pin(visibility::is_agent_for(Some(recipient), ticket)).await
    } else {
        Box::pin(visibility::can_view(Some(recipient), ticket)).await
    }
}

/// Loads, checks and renders a queued notification; `None` when it no longer applies.
///
/// # Errors
///
/// A database error.
pub async fn render(job: &DeliverTicketNotification) -> Result<Option<TicketNotification>, TicketsError> {
    let Some(ticket) = Ticket::query().find(job.ticket_id).await? else {
        return Ok(None);
    };
    let comment = match job.detail.comment {
        Some(id) => match Comment::query().find(id).await? {
            Some(comment) => Some(comment),
            None => return Ok(None),
        },
        None => None,
    };
    let comment_needed = matches!(
        job.kind,
        NotificationType::Replied
            | NotificationType::RequesterReplied
            | NotificationType::NoteAdded
            | NotificationType::Mentioned
    );
    if comment_needed && comment.is_none() {
        return Ok(None);
    }
    if !should_send(job.kind, &ticket, comment.as_ref(), &job.detail, &job.recipient).await {
        return Ok(None);
    }
    let target = match job.detail.target {
        Some(id) => match Ticket::query().find(id).await? {
            Some(target) => Some(target),
            None => return Ok(None),
        },
        None => None,
    };
    Ok(Some(
        Box::pin(compose(job, &ticket, comment.as_ref(), target.as_ref())).await?,
    ))
}

// One arm per notification type, as the PHP notification classes.
#[allow(clippy::too_many_lines)]
async fn compose(
    job: &DeliverTicketNotification,
    ticket: &Ticket,
    comment: Option<&Comment>,
    target: Option<&Ticket>,
) -> Result<TicketNotification, TicketsError> {
    let reference = ticket.reference.as_str();
    let raw_subject = ticket.subject.as_str();
    let subject_line = mail_text::escape(raw_subject);
    let author_name = match comment.and_then(|comment| comment.actor_type.clone().zip(comment.actor_id)) {
        Some((kind, id)) => Box::pin(parties::display_name(&ModelRef::new(kind, id))).await,
        None => None,
    };
    let author = author_name
        .as_deref()
        .map_or_else(|| line("someone", &[]), mail_text::escape);
    let excerpt = comment.map_or_default(|comment| mail_text::excerpt(&comment.comment));
    let base = [("reference", reference), ("subject", raw_subject)];
    let body = [("reference", reference), ("subject", subject_line.as_str())];
    let mut payload = Map::new();
    payload.insert("type".to_owned(), json!(job.kind.as_str()));
    payload.insert("ticket".to_owned(), json!(reference));
    payload.insert("subject".to_owned(), json!(raw_subject));
    let comment_data = |payload: &mut Map<String, Value>| {
        payload.insert("comment".to_owned(), json!(comment.map(|comment| comment.id)));
        payload.insert("author".to_owned(), json!(author_name));
    };
    let (subject, lines) = match job.kind {
        NotificationType::Created => (
            line("created.subject", &base),
            vec![
                line("created.line", &body),
                line("created.follow_up", &[("reference", reference)]),
            ],
        ),
        NotificationType::Assigned => {
            let assignee = match &job.detail.assignee {
                Some(assignee) => Box::pin(parties::display_name(assignee)).await,
                None => None,
            };
            let shown = assignee
                .as_deref()
                .map_or_else(|| line("someone", &[]), mail_text::escape);
            let mut lines = vec![line(
                "assigned.line",
                &[
                    ("reference", reference),
                    ("subject", subject_line.as_str()),
                    ("assignee", shown.as_str()),
                ],
            )];
            if let Some(priority) = Box::pin(Priorities::current()).await.get(&ticket.priority) {
                lines.push(line("assigned.priority", &[("priority", priority.label().as_str())]));
            }
            payload.insert("assignee".to_owned(), json!(assignee));
            (line("assigned.subject", &base), lines)
        }
        NotificationType::Replied => {
            comment_data(&mut payload);
            (
                line("replied.subject", &base),
                vec![line("replied.line", &body), excerpt],
            )
        }
        NotificationType::RequesterReplied => {
            comment_data(&mut payload);
            let replace = [
                ("author", author.as_str()),
                ("reference", reference),
                ("subject", subject_line.as_str()),
            ];
            (
                line("requester_replied.subject", &base),
                vec![line("requester_replied.line", &replace), excerpt],
            )
        }
        NotificationType::NoteAdded => {
            comment_data(&mut payload);
            let replace = [
                ("author", author.as_str()),
                ("reference", reference),
                ("subject", subject_line.as_str()),
            ];
            (
                line("note_added.subject", &base),
                vec![line("note_added.line", &replace), excerpt, line("internal", &[])],
            )
        }
        NotificationType::Mentioned => {
            comment_data(&mut payload);
            let replace = [
                ("author", author.as_str()),
                ("reference", reference),
                ("subject", subject_line.as_str()),
            ];
            let mut lines = vec![line("mentioned.line", &replace), excerpt];
            if internal(job.kind, comment) {
                lines.push(line("internal", &[]));
            }
            (line("mentioned.subject", &base), lines)
        }
        NotificationType::StatusChanged => {
            let change = job.detail.change.clone().unwrap_or_else(|| RESOLVED.to_owned());
            let mut lines = vec![line(&format!("status_changed.{change}.line"), &body)];
            if let Some(status) = ticket.state() {
                lines.push(line("status_changed.status", &[("status", status.label().as_str())]));
            }
            payload.insert("change".to_owned(), json!(change));
            payload.insert("status".to_owned(), json!(ticket.status));
            (line(&format!("status_changed.{change}.subject"), &base), lines)
        }
        NotificationType::Overdue | NotificationType::DueSoon => {
            let due_at = job.detail.due_at.unwrap_or_else(dates::now);
            let due = due_text(due_at);
            let prefix = job.kind.as_str();
            payload.insert("due_at".to_owned(), json!(dates::iso(due_at)));
            (
                line(&format!("{prefix}.subject"), &base),
                vec![line(
                    &format!("{prefix}.line"),
                    &[
                        ("reference", reference),
                        ("subject", subject_line.as_str()),
                        ("due", due.as_str()),
                    ],
                )],
            )
        }
        NotificationType::Merged => {
            let target_reference = target.map_or("", |target| target.reference.as_str());
            payload.insert("target".to_owned(), json!(target_reference));
            (
                line(
                    "merged.subject",
                    &[
                        ("reference", reference),
                        ("target", target_reference),
                        ("subject", raw_subject),
                    ],
                ),
                vec![
                    line(
                        "merged.line",
                        &[
                            ("reference", reference),
                            ("target", target_reference),
                            ("subject", subject_line.as_str()),
                        ],
                    ),
                    line("merged.follow_up", &[("target", target_reference)]),
                ],
            )
        }
    };
    let name = Box::pin(parties::display_name(&job.recipient)).await;
    let greeting = match &name {
        Some(name) => line("greeting", &[("name", mail_text::escape(name).as_str())]),
        None => line("greeting_anonymous", &[]),
    };
    let linked = target.unwrap_or(ticket);
    let url = Box::pin(url(linked, &job.recipient)).await;
    let action = url.map(|url| (line("action", &[("reference", linked.reference.as_str())]), url));
    Ok(TicketNotification {
        kind: job.kind,
        recipient: job.recipient.clone(),
        email: Box::pin(parties::mail_address(&job.recipient)).await,
        subject: mail_text::one_line(&subject),
        greeting,
        lines,
        action,
        payload,
    })
}

/// The button: a fresh signed guest link for a guest, `TICKETS_NOTIFICATIONS_URL` for anyone
/// else, or none.
async fn url(ticket: &Ticket, recipient: &ModelRef) -> Option<String> {
    let config = TicketsConfig::current();
    if recipient.kind == guest_morph() {
        if config.guests_revoke_on_close.0 && ticket.status_category() == Some(StatusCategory::Closed) {
            return None;
        }
        // Minted through the action, never the API, so a bound fake records no link the host
        // never asked for.
        return crate::actions::guests::IssueGuestLink
            .execute(ticket.clone(), Some(recipient.clone()))
            .await
            .ok();
    }
    config.notification_url(&ticket.reference).ok().flatten()
}
