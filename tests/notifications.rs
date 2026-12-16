//! Notifications delivered for real (the queue runs them in line): who gets which, through the
//! default mail notifier and through a host notifier.

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::{Arc, Mutex};

use comments_for_rust_laravel::MentionResolver;
use comments_for_rust_laravel::data::Mentioned;
use laravel::mail;
use laravel::testing::prelude::*;
use laravel::time::{SignedDuration, Timestamp};
use package_toolkit_for_rust_laravel::async_trait;
use tickets_for_rust_laravel::data::{GuestData, ReplyData};
use tickets_for_rust_laravel::enums::NotificationType;
use tickets_for_rust_laravel::notifications::{MailTicketNotifier, TicketNotification, TicketNotifier};
use tickets_for_rust_laravel::{TicketsError, tickets};

use common::r;

#[derive(Default)]
struct Captured(Mutex<Vec<(TicketNotification, Vec<String>)>>);

#[async_trait]
impl TicketNotifier for Captured {
    async fn deliver(&self, notification: &TicketNotification, channels: &[String]) -> Result<(), TicketsError> {
        self.0.lock().unwrap().push((notification.clone(), channels.to_vec()));
        Ok(())
    }
}

fn notified() -> Application {
    common::configure_with(&[
        (
            "TICKETS_NOTIFICATIONS_URL",
            "https://desk.example.test/tickets/{reference}",
        ),
        ("TICKETS_NOTIFICATIONS_CHANNELS", "mail,database"),
    ])
    .with_services(|app| {
        app.instance_as(Arc::new(ByName) as Arc<dyn MentionResolver>);
    })
    .create()
}

// The PHP fixture's `MentionResolver`: a handle names a user.
struct ByName;

#[async_trait]
impl MentionResolver for ByName {
    async fn resolve(&self, handle: &str) -> laravel::Result<Mentioned> {
        let user = common::User::query()
            .filter(common::User::name.eq(handle))
            .first()
            .await?;
        Ok(user.map_or(Mentioned::Nobody, |user| Mentioned::Model(r(&user))))
    }
}

#[laravel::test(app = notified)]
async fn every_type_reaches_its_people(app: Application) -> laravel::Result<()> {
    Box::pin(flow(&app)).await
}

async fn flow(app: &Application) -> laravel::Result<()> {
    let captured = Arc::new(Captured::default());
    app.swap_as(captured.clone() as Arc<dyn TicketNotifier>);
    let start: Timestamp = "2026-01-05T09:00:00Z".parse()?;
    app.travel_to(start);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let cy = common::user("Cy", true).await?;
    let ops = common::team("Ops", &[&grace, &cy]).await?;
    common::user("Linus", true).await?;

    let ticket = tickets()
        .make()
        .subject("Printer *jammed*")
        .requester(r(&ada))
        .by(Some(r(&ada)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&grace)));
    handle.assign(r(&ops)).await?;
    handle.reply(ReplyData::new("On it."), None).await?;
    handle.note(ReplyData::new("Roller worn out, @Linus knows.")).await?;
    let mut requester = tickets().for_ticket(&ticket).by(Some(r(&ada)));
    requester.reply(ReplyData::new("Thanks!"), None).await?;
    handle.start().await?;
    handle.due(Some(start + SignedDuration::from_hours(1))).await?;
    app.travel_to(start + SignedDuration::from_mins(30));
    tickets().sweep().await?;
    app.travel_to(start + SignedDuration::from_hours(2));
    tickets().sweep().await?;
    let other = tickets()
        .make()
        .subject("Same printer")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    tickets()
        .for_ticket(&other)
        .by(Some(r(&grace)))
        .merge_into(&ticket, None)
        .await?;

    handle.resolve(Some("Fixed.".into())).await?;
    let sent = captured.0.lock().unwrap().clone();
    let kinds: Vec<NotificationType> = sent.iter().map(|(notification, _)| notification.kind).collect();
    for kind in NotificationType::ALL {
        assert!(kinds.contains(kind), "no {kind:?} notification in {kinds:?}");
    }
    for (notification, channels) in &sent {
        assert_eq!(channels, &["mail".to_owned(), "database".to_owned()]);
        assert_eq!(notification.email.is_some(), notification.recipient.kind == "User");
        let text = notification.text();
        assert!(text.starts_with(&notification.greeting));
        let (_, url) = notification
            .action
            .clone()
            .expect("every notification links the ticket");
        assert!(url.starts_with("https://desk.example.test/tickets/"), "{url}");
        assert!(text.contains(&url));
        assert!(!notification.payload.is_empty());
    }
    // The actor isn't told about their own change; the note never reaches the requester.
    assert!(!sent.iter().any(|(notification, _)| {
        notification.kind == NotificationType::NoteAdded && notification.recipient == r(&ada)
    }));
    assert!(!sent.iter().any(|(notification, _)| {
        notification.kind == NotificationType::Replied && notification.recipient == r(&grace)
    }));
    // User-written text is escaped for Markdown.
    assert!(
        sent.iter()
            .any(|(notification, _)| notification.subject.contains("\\*jammed\\*")
                || notification.lines.iter().any(|line| line.contains("\\*jammed\\*")))
    );
    Ok(())
}

#[laravel::test(app = common::create)]
async fn the_default_notifier_mails(app: Application) -> laravel::Result<()> {
    let mails = mail::fake();
    app.swap_as(Arc::new(MailTicketNotifier) as Arc<dyn TicketNotifier>);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Mailed")
        .requester(r(&ada))
        .by(Some(r(&ada)))
        .create()
        .await?;
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .reply(ReplyData::new("Hello."), None)
        .await?;
    mails.assert_sent_where::<TicketNotification>(|mail| {
        mail.mailable().kind == NotificationType::Replied && mail.mailable().email.as_deref() == Some("ada@example.com")
    });
    Ok(())
}

#[laravel::test(app = common::create)]
async fn guests_are_mailed_their_link(app: Application) -> laravel::Result<()> {
    let mails = mail::fake();
    app.swap_as(Arc::new(MailTicketNotifier) as Arc<dyn TicketNotifier>);
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Locked out")
        .guest(GuestData::new([
            ("name", serde_json::json!("Gus")),
            ("email", serde_json::json!("gus@example.test")),
        ]))
        .as_system()
        .create()
        .await?;
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .reply(ReplyData::new("Try again."), None)
        .await?;
    mails.assert_sent_where::<TicketNotification>(|mail| {
        mail.mailable().email.as_deref() == Some("gus@example.test")
            && mail
                .mailable()
                .action
                .as_ref()
                .is_none_or(|(_, url)| url.contains("signature="))
    });
    Ok(())
}

#[laravel::test(app = off)]
async fn switched_off_nothing_is_sent(app: Application) -> laravel::Result<()> {
    let mails = mail::fake();
    app.swap_as(Arc::new(MailTicketNotifier) as Arc<dyn TicketNotifier>);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Quiet")
        .requester(r(&ada))
        .by(Some(r(&grace)))
        .create()
        .await?;
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .reply(ReplyData::new("Shh."), None)
        .await?;
    mails.assert_sent_times::<TicketNotification>(0);
    Ok(())
}

fn off() -> Application {
    common::configure_with(&[("TICKETS_NOTIFICATIONS_OFF", "created,replied")]).create()
}

// Chat review A: a subject with a line break reached the mail subject, which the mailer refuses.
#[laravel::test(app = common::create)]
async fn a_subject_with_line_breaks_is_still_mailed(app: Application) -> laravel::Result<()> {
    let mails = mail::fake();
    app.swap_as(Arc::new(MailTicketNotifier) as Arc<dyn TicketNotifier>);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Printer\r\non\tfire")
        .requester(r(&ada))
        .by(Some(r(&ada)))
        .create()
        .await?;
    assert_eq!(ticket.subject, "Printer\r\non\tfire", "stored as given");
    tickets()
        .for_ticket(&ticket)
        .by(Some(r(&grace)))
        .reply(ReplyData::new("Hello."), None)
        .await?;
    mails.assert_sent_where::<TicketNotification>(|mail| {
        mail.mailable().kind == NotificationType::Replied
            && mail.mailable().email.as_deref() == Some("ada@example.com")
            && !mail.mailable().subject.chars().any(char::is_control)
            && mail.mailable().subject.contains("Printer on fire")
    });
    Ok(())
}

/// A trashed requester or assignee is told nothing: PHP reads them through `morphTo`, which the
/// `SoftDeletes` scope narrows.
#[laravel::test(app = notified)]
async fn trashed_people_are_not_notified(app: Application) -> laravel::Result<()> {
    let captured = Arc::new(Captured::default());
    app.swap_as(captured.clone() as Arc<dyn TicketNotifier>);
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let cy = common::user("Cy", true).await?;
    let ticket = tickets()
        .make()
        .subject("Printer")
        .requester(r(&ada))
        .by(Some(r(&ada)))
        .create()
        .await?;
    let mut handle = tickets().for_ticket(&ticket).by(Some(r(&cy)));
    handle.assign(r(&grace)).await?;
    let told = |who: &common::User| {
        captured
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(notification, _)| notification.recipient == r(who))
            .count()
    };
    handle.reply(ReplyData::new("On it."), None).await?;
    handle.note(ReplyData::new("Roller worn out.")).await?;
    assert!(told(&ada) > 0 && told(&grace) > 0);

    common::trash(&ada).await?;
    common::trash(&grace).await?;
    captured.0.lock().unwrap().clear();
    handle.reply(ReplyData::new("Still on it."), None).await?;
    handle.note(ReplyData::new("New roller ordered.")).await?;
    assert_eq!((told(&ada), told(&grace)), (0, 0));
    Ok(())
}
