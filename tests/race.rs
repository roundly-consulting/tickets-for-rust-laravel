//! Ticket numbers stay unique under concurrency (the PHP `ReferenceRaceTest`): many requests open
//! tickets in one sequence at once, and every number from 1 up is handed out exactly once. A row
//! lock on PostgreSQL and MySQL, where every racer must succeed on its own (the package retries a
//! deadlock); SQLite serialises writers (its busy refusals are retried, as a host would).

// Integer host keys and ticket ids; `tests/string_keys.rs` covers the `uuid-keys` / `ulid-keys` /
// `uuid-ids` / `ulid-ids` builds.
#![cfg(not(any(
    feature = "uuid-keys",
    feature = "ulid-keys",
    feature = "uuid-ids",
    feature = "ulid-ids"
)))]
// Spawning a ticket creation proves its future `Send` through the whole action graph.
#![recursion_limit = "256"]

mod common;

use std::collections::BTreeSet;

use laravel::testing::prelude::*;
use tickets_for_rust_laravel::{Ticket, TicketsError, tickets};

use common::r;

/// The tests share one database: they run one at a time.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How many tickets open at once.
const RACERS: usize = 16;

/// A real database the tasks share (no per-test transaction): a file on SQLite, the CI database
/// on PostgreSQL.
fn create() -> Application {
    let connection = std::env::var("DB_CONNECTION").unwrap_or_else(|_| "sqlite".to_owned());
    let url = if connection == "sqlite" {
        let path = std::env::temp_dir().join(format!("tickets-race-{}.sqlite", std::process::id()));
        let _ = std::fs::remove_file(&path);
        format!("sqlite://{}?mode=rwc&busy_timeout=5000", path.display())
    } else {
        std::env::var("DATABASE_URL").unwrap_or_default()
    };
    let mut envs = common::environment(&[]);
    envs.retain(|(key, _)| key != "DB_CONNECTION" && key != "DATABASE_URL");
    envs.push(("DB_CONNECTION".to_owned(), connection));
    envs.push(("DATABASE_URL".to_owned(), url));
    common::bare(envs).create()
}

/// Opens one ticket; on SQLite, retrying while the database is too busy to take the write.
async fn open(
    requester: package_toolkit_for_rust_laravel::reference::ModelRef,
    index: usize,
) -> Result<Ticket, TicketsError> {
    let sqlite = std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite");
    let mut attempts = 0;
    loop {
        attempts += 1;
        let outcome = Box::pin(
            tickets()
                .make()
                .subject(format!("Racer {index}"))
                .requester(requester.clone())
                .as_system()
                .create(),
        )
        .await;
        match outcome {
            Err(TicketsError::Framework(_)) if sqlite && attempts < 400 => tokio::task::yield_now().await,
            outcome => return outcome,
        }
    }
}

#[laravel::test(app = create)]
async fn references_are_unique_under_concurrency(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    // A28: several rounds on a fresh table; MySQL deadlocked the first inserts of a scope.
    for _ in 0..5 {
        Box::pin(round(&app)).await?;
    }
    Ok(())
}

async fn round(app: &Application) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let requester = r(&common::user("Ada", false).await?);
    let tasks: Vec<_> = (0..RACERS)
        .map(|index| {
            let requester = requester.clone();
            laravel::task::spawn(async move { open(requester, index).await })
        })
        .collect();
    let mut numbers = BTreeSet::new();
    for task in tasks {
        let ticket = task.await??;
        assert!(
            numbers.insert(ticket.number),
            "number {} handed out twice",
            ticket.number
        );
    }
    let expected: BTreeSet<i64> = (1..=i64::try_from(RACERS).unwrap_or_default()).collect();
    assert_eq!(numbers, expected);
    let stored = Ticket::query().count().await?;
    assert_eq!(stored, u64::try_from(RACERS).unwrap_or_default());
    Ok(())
}

// B24: on MySQL's REPEATABLE READ, the tag lookup after `lock:tags` was a plain read of the
// snapshot an earlier read opened, so a tag another request had just committed was missed and
// created twice (global tags have NULL scope columns, which a unique index does not compare).
#[laravel::test(app = create)]
async fn a_tag_committed_meanwhile_is_found(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    if std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite") {
        // SQLite serialises writers; the stale snapshot can't happen there.
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let requester = r(&common::user("Ada", false).await?);
    let (opened, wait_opened) = tokio::sync::oneshot::channel::<()>();
    let (committed, wait_committed) = tokio::sync::oneshot::channel::<()>();
    let first = {
        let requester = requester.clone();
        laravel::task::spawn(async move {
            laravel::db::transaction(async move |_tx| {
                // The snapshot opens here, before the other request commits its tag.
                tickets_for_rust_laravel::TicketTag::query().count().await?;
                let _ = opened.send(());
                let _ = wait_committed.await;
                Box::pin(
                    tickets()
                        .make()
                        .subject("First")
                        .requester(requester)
                        .tags(["Urgent"])
                        .as_system()
                        .create(),
                )
                .await
                .map_err(laravel::Error::from)
            })
            .await
        })
    };
    let _ = wait_opened.await;
    Box::pin(
        tickets()
            .make()
            .subject("Second")
            .requester(requester)
            .tags(["Urgent"])
            .as_system()
            .create(),
    )
    .await?;
    let _ = committed.send(());
    first.await??;
    assert_eq!(tickets_for_rust_laravel::TicketTag::query().count().await?, 1);
    Ok(())
}

// B29: an explicit watch that met an automatic row its read did not see (here: MySQL's
// REPEATABLE READ snapshot) kept the row automatic, so the next unwatch-on-unassign dropped it.
#[laravel::test(app = create)]
async fn an_explicit_watch_makes_a_racing_auto_row_explicit(app: Application) -> laravel::Result<()> {
    let _serial = SERIAL.lock().await;
    if std::env::var("DB_CONNECTION").map_or(true, |connection| connection == "sqlite") {
        return Ok(());
    }
    app.command("migrate:fresh --force").await.assert_successful();
    let ada = common::user("Ada", false).await?;
    let grace = common::user("Grace", true).await?;
    let ticket = tickets()
        .make()
        .subject("Watched")
        .requester(r(&ada))
        .as_system()
        .create()
        .await?;
    let (opened, wait_opened) = tokio::sync::oneshot::channel::<()>();
    let (committed, wait_committed) = tokio::sync::oneshot::channel::<()>();
    let explicit = {
        let (ticket, grace) = (ticket.clone(), r(&grace));
        laravel::task::spawn(async move {
            laravel::db::transaction(async move |_tx| {
                tickets_for_rust_laravel::TicketWatcher::query().count().await?;
                let _ = opened.send(());
                let _ = wait_committed.await;
                let handle = tickets().for_ticket(&ticket).as_system();
                Box::pin(handle.watchers().add(grace))
                    .await
                    .map_err(laravel::Error::from)?;
                Ok(())
            })
            .await
        })
    };
    let _ = wait_opened.await;
    laravel::db::table("ticket_watchers")
        .insert(
            laravel::db::Values::new()
                .set("ticket_id", ticket.id)
                .set("watcher_type", "User")
                .set("watcher_id", grace.id)
                .set("auto", true)
                .set("created_at", laravel::time::Timestamp::now()),
        )
        .await?;
    let _ = committed.send(());
    explicit.await??;
    let row = tickets_for_rust_laravel::TicketWatcher::query()
        .filter(tickets_for_rust_laravel::TicketWatcher::watcher_id.eq(grace.id))
        .first()
        .await?;
    assert_eq!(row.map(|row| row.auto), Some(false));
    Ok(())
}
