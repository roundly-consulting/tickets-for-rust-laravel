//! Every error's code, status and translated message (the PHP exception renderers' `code`).

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
#![allow(clippy::unused_async)]

mod common;

use attributes_for_rust_laravel::AttributesError;
use comments_for_rust_laravel::CommentsError;
use laravel::testing::prelude::*;
use lifecycle_for_rust_laravel::LifecycleError;
use media_library_for_rust_laravel::MediaError;
use tickets_for_rust_laravel::TicketsError;
use tickets_for_rust_laravel::error::FieldErrors;

fn text(value: &str) -> String {
    value.to_owned()
}

#[allow(clippy::too_many_lines)]
fn cases() -> Vec<(TicketsError, &'static str, u16)> {
    let reference = || text("TCK-1");
    let mut two = FieldErrors::new();
    two.insert("subject".into(), vec!["First.".into(), "Second.".into()]);
    let mut three = two.clone();
    three.insert("priority".into(), vec!["Third.".into()]);
    vec![
        (TicketsError::ActivityAppendOnly, "server_error", 500),
        (
            TicketsError::DuplicateReference { reference: reference() },
            "duplicate_reference",
            409,
        ),
        (
            TicketsError::TicketNotFound { reference: reference() },
            "ticket_not_found",
            404,
        ),
        (TicketsError::Trashed { reference: reference() }, "ticket_trashed", 409),
        (TicketsError::Closed { reference: reference() }, "ticket_closed", 409),
        (
            TicketsError::Blocked {
                reference: reference(),
                blockers: vec![text("TCK-2")],
            },
            "ticket_blocked",
            409,
        ),
        (
            TicketsError::InvalidTicket {
                key: "ticket.requester_required",
            },
            "validation_failed",
            422,
        ),
        (TicketsError::Validation(FieldErrors::new()), "validation_failed", 422),
        (TicketsError::Validation(two), "validation_failed", 422),
        (TicketsError::Validation(three), "validation_failed", 422),
        (TicketsError::invalid("subject", "Bad."), "validation_failed", 422),
        (TicketsError::FieldUnknown { key: text("serial") }, "unknown_field", 422),
        (
            TicketsError::FieldNotEditable { key: text("serial") },
            "field_not_editable",
            422,
        ),
        (
            TicketsError::FieldLocked {
                kind: "type",
                key: text("serial"),
                options: Vec::new(),
            },
            "field_type_locked",
            409,
        ),
        (
            TicketsError::FieldLocked {
                kind: "encryption",
                key: text("serial"),
                options: Vec::new(),
            },
            "field_type_locked",
            409,
        ),
        (
            TicketsError::FieldLocked {
                kind: "options",
                key: text("color"),
                options: vec![text("red")],
            },
            "field_type_locked",
            409,
        ),
        (
            TicketsError::InvalidField {
                key_message: "field.rule_not_allowed",
                key: text("serial"),
                rule: text("exists"),
            },
            "invalid_field",
            422,
        ),
        (
            TicketsError::FieldNotFilterable {
                key_message: "field.not_filterable",
                key: text("serial"),
            },
            "unknown_field",
            422,
        ),
        (
            TicketsError::InvalidCategory {
                key_message: "category.too_deep",
                max: 3,
                value: text("x"),
            },
            "invalid_category",
            422,
        ),
        (
            TicketsError::InvalidTag {
                key_message: "tag.invalid_color",
                value: text("x"),
            },
            "invalid_tag",
            422,
        ),
        (
            TicketsError::InvalidLink {
                key_message: "link.self",
                kind: text("blocks"),
                reference: reference(),
                max: 3,
            },
            "invalid_link",
            422,
        ),
        (
            TicketsError::InvalidMerge {
                key_message: "merge.same",
                reference: reference(),
                last: reference(),
            },
            "invalid_merge",
            422,
        ),
        (
            TicketsError::InvalidAssignee {
                key_message: "assignee.not_an_assignee",
                class: text("Robot"),
            },
            "invalid_assignee",
            422,
        ),
        (
            TicketsError::InvalidProject {
                key_message: "project.invalid_prefix",
                value: text("x"),
            },
            "invalid_project",
            422,
        ),
        (TicketsError::WatcherNoActor, "invalid_watcher", 422),
        (
            TicketsError::InvalidGuest {
                key_message: "guest.unknown_field",
                field: text("x"),
            },
            "validation_failed",
            422,
        ),
        (
            TicketsError::UnknownAlias {
                kind: text("requesters"),
                alias: text("robot"),
                key: None,
            },
            "unknown_requester_type",
            422,
        ),
        (
            TicketsError::UnknownAlias {
                kind: text("assignables"),
                alias: text("robot"),
                key: Some(text("1")),
            },
            "unknown_assignee_type",
            422,
        ),
        (
            TicketsError::UnknownAlias {
                kind: text("watchables"),
                alias: text("robot"),
                key: None,
            },
            "unknown_watcher_type",
            422,
        ),
        (
            TicketsError::UnknownAlias {
                kind: text("projects"),
                alias: text("robot"),
                key: None,
            },
            "unknown_project_type",
            422,
        ),
        (
            TicketsError::UnknownAlias {
                kind: text("other"),
                alias: text("robot"),
                key: None,
            },
            "unknown_type",
            422,
        ),
        (
            TicketsError::UnknownTransition {
                transition: text("fly"),
            },
            "unknown_transition",
            422,
        ),
        (
            TicketsError::BrokenLifecycle {
                class: text("Ticket"),
                problem: text("none"),
            },
            "server_error",
            500,
        ),
        (
            TicketsError::AccessDenied {
                key_message: "conversation.not_a_participant",
                reference: reference(),
            },
            "access_denied",
            403,
        ),
        (
            TicketsError::GuestAccessDenied {
                key_message: "guest.link_invalid",
                reference: reference(),
            },
            "guest_link_invalid",
            403,
        ),
        (TicketsError::Forbidden, "forbidden", 403),
        (
            TicketsError::CommentNotFound {
                comment: text("9"),
                reference: reference(),
            },
            "comment_not_found",
            404,
        ),
        (
            TicketsError::AttachmentNotFound {
                media: text("x"),
                reference: reference(),
            },
            "attachment_not_found",
            404,
        ),
        (
            TicketsError::RecordNotFound {
                record: "link",
                id: text("1"),
                reference: reference(),
            },
            "link_not_found",
            404,
        ),
        (
            TicketsError::RecordNotFound {
                record: "category",
                id: text("1"),
                reference: reference(),
            },
            "category_not_found",
            404,
        ),
        (
            TicketsError::RecordNotFound {
                record: "field",
                id: text("1"),
                reference: reference(),
            },
            "field_not_found",
            404,
        ),
        (
            TicketsError::RecordNotFound {
                record: "tag",
                id: text("1"),
                reference: reference(),
            },
            "tag_not_found",
            404,
        ),
        (TicketsError::from(CommentsError::Locked), "ticket_closed", 409),
        (TicketsError::from(CommentsError::Unauthorized), "forbidden", 403),
        (TicketsError::from(CommentsError::Rejected), "comment_rejected", 422),
        (
            TicketsError::from(CommentsError::EmptyBody),
            "invalid_comment_body",
            422,
        ),
        (
            TicketsError::from(CommentsError::BodyTooLong { max: 5 }),
            "invalid_comment_body",
            422,
        ),
    ]
}

/// Errors PHP does not map (it rethrows them): no `code`, the dependency's own status, and a
/// 5xx one is reported.
fn unmapped() -> Vec<(TicketsError, u16)> {
    vec![
        (TicketsError::from(CommentsError::ForeignParent), 422),
        (TicketsError::from(AttributesError::Unknown { name: text("x") }), 422),
        (TicketsError::from(MediaError::DirectUploadExpired), 410),
        (
            TicketsError::from(MediaError::FileCannotBeWritten {
                path: text("a/b.txt"),
                disk: text("local"),
            }),
            500,
        ),
        (TicketsError::from(LifecycleError::ScheduleChanged(1)), 409),
    ]
}

#[laravel::test(app = common::create)]
async fn every_error_has_its_code_status_and_message(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let mut wrong = Vec::new();
    for (error, code, status) in cases() {
        let message = error.to_string();
        let got = (error.code(), laravel::Error::from(error.clone()).status().as_u16());
        if got != (code.to_owned(), status) || message.is_empty() || message.contains("tickets::") {
            wrong.push(format!("{error:?}: {got:?} / {message}"));
        }
        // Through the framework error and back, it stays itself.
        assert_eq!(TicketsError::lift(laravel::Error::from(error.clone())).code(), code);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let errors = TicketsError::invalid("subject", "Bad.");
    assert_eq!(errors.errors().map(FieldErrors::len), Some(1));
    assert!(TicketsError::Forbidden.errors().is_none());
    // Mapped companion errors lift to their own variants; the rest stay the framework's.
    assert!(matches!(
        TicketsError::lift(laravel::Error::from(CommentsError::Rejected)),
        TicketsError::Comments(_)
    ));
    for (error, status) in unmapped() {
        let TicketsError::Framework(inner) = &error else {
            panic!("{error:?} is mapped");
        };
        assert_eq!(
            (error.code(), inner.status().as_u16()),
            ("server_error".to_owned(), status),
            "{error:?}"
        );
        assert!(matches!(TicketsError::lift(inner.clone()), TicketsError::Framework(_)));
    }
    assert!(matches!(
        TicketsError::lift(laravel::Error::msg("boom")),
        TicketsError::Framework(_)
    ));
    Ok(())
}
