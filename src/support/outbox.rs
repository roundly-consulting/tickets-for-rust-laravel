//! The order ticket events reach listeners in, as in the PHP twin. There every event is
//! dispatched after commit, and Laravel runs the callbacks of a nested transaction (a
//! lifecycle transition, a guest-access bump) when that nested level commits, ahead of the
//! outer level's: a ticket filed with an assignee announces its automatic `open` transition
//! before `TicketCreated`. Laravel Rust defers every event to the outermost commit in dispatch
//! order, so the package collects its events per level here and dispatches them, in the PHP
//! order, when the outermost level completes (still inside the transaction: Laravel Rust then
//! delivers them after commit, and a rollback discards them).

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;

use laravel::event;

type Dispatch = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = laravel::Result<()>> + Send>> + Send>;

#[derive(Default)]
struct Outbox {
    levels: Vec<Level>,
    committed: Vec<Dispatch>,
}

/// One open level: the events of its completed nested levels (which Laravel runs first), then
/// its own.
#[derive(Default)]
struct Level {
    nested: Vec<Dispatch>,
    own: Vec<Dispatch>,
}

tokio::task_local! {
    static OUTBOX: RefCell<Outbox>;
}

fn boxed<E: Send + Sync + 'static>(event: E) -> Dispatch {
    Box::new(move || Box::pin(event::dispatch(event)))
}

/// Records `event` on the current level, or dispatches it at once outside one.
pub(crate) async fn record<E: Send + Sync + 'static>(event: E) -> laravel::Result<()> {
    let mut pending = Some(boxed(event));
    let _ = OUTBOX.try_with(|outbox| {
        if let Some(level) = outbox.borrow_mut().levels.last_mut()
            && let Some(dispatch) = pending.take()
        {
            level.own.push(dispatch);
        }
    });
    match pending {
        Some(dispatch) => Box::pin(dispatch()).await,
        None => Ok(()),
    }
}

/// Runs `work` as one level. A level that succeeds hands its events to its parent level (so a
/// parent that fails drops them too); the outermost level then dispatches everything staged, in
/// order, until nothing is left: an at-dispatch listener that runs another ticket action stages
/// that action's events, and they go out too. A failed level drops its events.
pub(crate) async fn level<T, E, F>(work: F) -> Result<T, E>
where
    F: Future<Output = Result<T, E>>,
    E: From<laravel::Error>,
{
    if OUTBOX.try_with(|_| ()).is_ok() {
        open();
        let result = work.await;
        close(result.is_ok());
        return result;
    }
    let outer = async {
        open();
        let result = work.await;
        close(result.is_ok());
        if result.is_ok() {
            loop {
                let staged = OUTBOX.with(|outbox| std::mem::take(&mut outbox.borrow_mut().committed));
                if staged.is_empty() {
                    break;
                }
                for dispatch in staged {
                    Box::pin(dispatch()).await.map_err(E::from)?;
                }
            }
        }
        result
    };
    OUTBOX.scope(RefCell::new(Outbox::default()), outer).await
}

fn open() {
    let _ = OUTBOX.try_with(|outbox| outbox.borrow_mut().levels.push(Level::default()));
}

fn close(keep: bool) {
    let _ = OUTBOX.try_with(|outbox| {
        let mut outbox = outbox.borrow_mut();
        if let Some(level) = outbox.levels.pop()
            && keep
        {
            let events = level.nested.into_iter().chain(level.own);
            match outbox.levels.last_mut() {
                Some(parent) => parent.nested.extend(events),
                None => outbox.committed.extend(events),
            }
        }
    });
}
