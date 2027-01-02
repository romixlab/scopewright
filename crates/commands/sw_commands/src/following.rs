//! A change feed that follows its connection (PLAT-8): when the connection is bound to another session, the feed
//! goes on with that session's changes from then on.
//!
//! The window's panels follow the changes on the person's connection, which moves to the session of the tab picked.
//! The new session's changes start with their `Positioned::Session` item, which tells a reader that it missed
//! changes and reads everything again. An agent's feed is of the project its call was for, and ends with that.

use crate::process::Process;
use crate::working::Fixed;
use futures_lite::{Stream, stream};
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::task::{Context, Poll};
use sw_actors::Connection;
use sw_api_types::SessionId;
use sw_session_api::Change;
use sw_session_host::feed::ReaderOf;
use wire_weaver::call::{Error, ItemStream, item_stream};
use wire_weaver::stream::Positioned;

/// Whose the readers of `connection` are.
pub(crate) fn reader_of(process: &Process, connection: Connection) -> ReaderOf {
    if process.is_person(connection) {
        ReaderOf::Person
    } else {
        ReaderOf::Other
    }
}

/// `changes` of the project `on`; for a window of the person's on `connection` then of each session it shows after.
pub(crate) fn follow(
    process: &Arc<Process>,
    connection: Connection,
    on: &Fixed,
    changes: ItemStream<Positioned<Change>>,
) -> ItemStream<Positioned<Change>> {
    if !process.is_person(connection) {
        return process.items_of(connection, on, changes);
    }
    let mut feed = Feed {
        process: Arc::downgrade(process),
        connection,
        on: on.1.id,
        changes,
    };
    item_stream(stream::poll_fn(move |cx| feed.poll(cx)))
}

/// Where a feed that follows its connection stands.
struct Feed {
    /// Weak: a reader keeps the feed, not the process.
    process: Weak<Process>,
    connection: Connection,
    /// The session whose changes the feed reads now.
    on: SessionId,
    changes: ItemStream<Positioned<Change>>,
}

impl Feed {
    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<Option<Result<Positioned<Change>, Error>>> {
        if let Err(error) = self.follow() {
            return Poll::Ready(Some(Err(error)));
        }
        match Pin::new(&mut self.changes).poll_next(cx) {
            // The session ended: its connections moved to another one.
            Poll::Ready(None) if self.moved() => {
                if let Err(error) = self.follow() {
                    return Poll::Ready(Some(Err(error)));
                }
                Pin::new(&mut self.changes).poll_next(cx)
            }
            polled => polled,
        }
    }

    /// Whether the connection is bound to another session than the one read; `false` once the process is gone.
    fn moved(&self) -> bool {
        self.process.upgrade().is_some_and(|process| process.window_session(self.connection).id != self.on)
    }

    /// Reads the changes of the connection's session from now on, when it is another one.
    fn follow(&mut self) -> Result<(), Error> {
        let Some(process) = self.process.upgrade() else {
            return Ok(());
        };
        let session = process.window_session(self.connection);
        if session.id != self.on {
            self.changes = session.feed.changes(None, ReaderOf::Person)?;
            self.on = session.id;
        }
        Ok(())
    }
}
