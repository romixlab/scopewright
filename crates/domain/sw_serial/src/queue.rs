//! The received chunks between the thread that reads a port and the one stream that takes them.
//!
//! The queue has limits, so a reader that falls behind costs a bounded amount of memory. What does not fit is dropped from
//! the front, and the positions of the bytes tell the loss: the stream says a gap of exactly the bytes lost. While nobody
//! reads, only the last moments are kept, so that a stream opened right after the port has what the board said as it
//! started.

use crate::chunks::Chunk;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use wire_weaver::call::{ItemStream, item_stream};
use wire_weaver::shrink_wrap::MaxLen;
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use ww_si::{Micros, Second};
use ww_uart::RxChunkOwned;

/// The most received bytes that wait for the stream: 90 s of a line at 115 200 Bd.
pub const RECEIVED_BYTES_MAX: usize = 1024 * 1024;

/// The most received chunks that wait for the stream, so that single bytes do not cost much more than their limit.
pub const RECEIVED_CHUNKS_MAX: usize = 16 * 1024;

/// How long received bytes are kept while nobody reads the port. Below the second by which a recording still places an
/// item at its own time.
const UNREAD_AGE_MAX: Micros<u64> = Micros::new(500_000);

/// The received chunks of a port.
#[derive(Debug, Default)]
pub(crate) struct Received {
    held: Mutex<Held>,
    /// Tells the stream of a chunk, an end or a stream that took its place.
    changed: Notify,
}

#[derive(Debug, Default)]
struct Held {
    /// Counts the times the port was opened: the positions start over in each.
    session: u32,
    is_open: bool,
    /// The chunks waiting, each with the position of its first byte.
    waiting: VecDeque<(u64, Chunk)>,
    bytes: usize,
    /// The position of the next byte received.
    next: u64,
    /// Counts the streams opened: the last one has the chunks.
    streams: u64,
    is_read: bool,
}

/// A stream of the received chunks.
struct Reading {
    of: Arc<Received>,
    /// Which stream it is.
    nth: u64,
    session: u32,
    /// The position it wants next.
    wants: u64,
}

impl Received {
    /// The port is open: what it receives from here on is counted from 0.
    pub(crate) fn begin(&self) {
        let mut held = self.held();
        held.session = held.session.wrapping_add(1);
        held.is_open = true;
        held.waiting.clear();
        (held.bytes, held.next) = (0, 0);
        drop(held);
        self.changed.notify_waiters();
    }

    /// The port is closed: its stream ends after what waits.
    pub(crate) fn end(&self) {
        self.held().is_open = false;
        self.changed.notify_waiters();
    }

    /// Takes a chunk the port received.
    pub(crate) fn push(&self, chunk: Chunk) {
        let mut held = self.held();
        let now = chunk.end;
        let len = chunk.bytes.len();
        let at = held.next;
        held.next += u64::try_from(len).unwrap_or(u64::MAX);
        held.bytes += len;
        held.waiting.push_back((at, chunk));
        while held.is_over(now) {
            let Some((_, lost)) = held.waiting.pop_front() else { break };
            held.bytes -= lost.bytes.len();
        }
        drop(held);
        self.changed.notify_waiters();
    }

    /// The chunks from `cursor` on, or all that wait; the stream opened before ends. It ends with the port.
    pub(crate) fn read(self: &Arc<Self>, cursor: Option<Cursor>) -> ItemStream<Positioned<RxChunkOwned>> {
        let mut held = self.held();
        held.streams += 1;
        held.is_read = true;
        let oldest = held.waiting.front().map_or(held.next, |(at, _)| *at);
        let resumed = cursor.filter(|cursor| cursor.session == held.session && cursor.pos <= held.next);
        let wants = resumed.map_or(oldest, |cursor| cursor.pos);
        let mut session = Session::new(held.session, wants);
        session.ended = cursor.map(|cursor| cursor.session).filter(|ended| *ended != held.session);
        let reading = Reading {
            of: Arc::clone(self),
            nth: held.streams,
            session: held.session,
            wants,
        };
        drop(held);
        self.changed.notify_waiters();
        let first = futures_lite::stream::once(Ok(Positioned::Session(session)));
        let rest = futures_lite::stream::unfold(reading, |mut reading| async move {
            let item = reading.next().await?;
            Some((Ok(item), reading))
        });
        item_stream(futures_lite::StreamExt::chain(first, rest))
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.held.lock().expect("a panic while the received bytes were held poisoned them")
    }
}

impl Held {
    /// Whether the oldest chunk has to go at `now`.
    fn is_over(&self, now: Micros<u64>) -> bool {
        let is_old = |(_, chunk): &(u64, Chunk)| now.get().saturating_sub(chunk.end.get()) > UNREAD_AGE_MAX.get();
        self.bytes > RECEIVED_BYTES_MAX
            || self.waiting.len() > RECEIVED_CHUNKS_MAX
            || (!self.is_read && self.waiting.front().is_some_and(is_old))
    }
}

impl Reading {
    /// The next chunk or gap; `None` once the port closed or another stream has the chunks.
    async fn next(&mut self) -> Option<Positioned<RxChunkOwned>> {
        let of = Arc::clone(&self.of);
        loop {
            // made before the look, so that a chunk that comes after it wakes this
            let changed = of.changed.notified();
            {
                let mut held = of.held();
                if held.streams != self.nth || held.session != self.session {
                    return None;
                }
                if let Some(item) = self.take(&mut held) {
                    return Some(item);
                }
                if !held.is_open {
                    return None;
                }
            }
            changed.await;
        }
    }

    fn take(&mut self, held: &mut Held) -> Option<Positioned<RxChunkOwned>> {
        // a cursor inside a chunk: the bytes read before are not told twice
        while held.waiting.front().is_some_and(|(at, _)| *at < self.wants) {
            let (_, read) = held.waiting.pop_front()?;
            held.bytes -= read.bytes.len();
        }
        let at = held.waiting.front()?.0;
        if at > self.wants {
            let gap = Positioned::Gap {
                run: Run::Live,
                at: self.wants,
                units: at - self.wants,
                cause: Cause::Device,
            };
            self.wants = at;
            return Some(gap);
        }
        let (pos, chunk) = held.waiting.pop_front()?;
        held.bytes -= chunk.bytes.len();
        let units = u64::try_from(chunk.bytes.len()).unwrap_or(u64::MAX);
        self.wants = pos + units;
        Some(Positioned::Item {
            pos,
            units,
            t: Some(Second::micro(chunk.at.get())),
            clock_epoch: None,
            run: Run::Live,
            value: RxChunkOwned {
                end: Some(Second::micro(chunk.end.get())),
                flags: chunk.flags,
                bytes: MaxLen::new(chunk.bytes).expect("a chunk ends at UART_CHUNK_MAX bytes"),
            },
        })
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        let mut held = self.of.held();
        if held.streams == self.nth {
            held.is_read = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_lite::StreamExt as _;
    use futures_lite::future::block_on;

    fn chunk(at_ms: u64, bytes: &[u8]) -> Chunk {
        let at = Micros::new(at_ms * 1_000);
        Chunk { at, end: at, flags: None, bytes: bytes.to_vec() }
    }

    /// The next item as text: "session", "@pos text" or "gap at+units".
    async fn next(items: &mut ItemStream<Positioned<RxChunkOwned>>) -> Option<String> {
        Some(match items.next().await?.expect("no error") {
            Positioned::Session(session) => format!("session from {}", session.live_from),
            Positioned::Item { pos, value, .. } => format!("@{pos} {}", String::from_utf8_lossy(&value.bytes)),
            Positioned::Gap { at, units, .. } => format!("gap {at}+{units}"),
            other => panic!("unexpected: {other:?}"),
        })
    }

    #[test]
    fn what_does_not_fit_is_told_as_a_gap() {
        block_on(async {
            let received = Arc::new(Received::default());
            received.begin();
            let mut items = received.read(None);
            assert_eq!(next(&mut items).await.as_deref(), Some("session from 0"));
            received.push(chunk(0, b"ab"));
            assert_eq!(next(&mut items).await.as_deref(), Some("@0 ab"));
            for _ in 0..RECEIVED_CHUNKS_MAX + 3 {
                received.push(chunk(1, b"xyz"));
            }
            assert_eq!(next(&mut items).await.as_deref(), Some("gap 2+9"), "three chunks of three bytes were dropped");
            assert_eq!(next(&mut items).await.as_deref(), Some("@11 xyz"));
        });
    }

    #[test]
    fn the_bytes_that_wait_have_a_limit_too() {
        let received = Arc::new(Received::default());
        received.begin();
        let _items = received.read(None);
        for _ in 0..RECEIVED_BYTES_MAX / 512 + 9 {
            received.push(chunk(1, &[0; 512]));
        }
        assert_eq!(received.held().bytes, RECEIVED_BYTES_MAX);
    }

    #[test]
    fn a_stream_opened_late_starts_with_the_last_moments() {
        block_on(async {
            let received = Arc::new(Received::default());
            received.begin();
            received.push(chunk(0, b"old"));
            received.push(chunk(1_000, b"boot"));
            received.push(chunk(1_200, b"ing"));
            let mut items = received.read(None);
            assert_eq!(next(&mut items).await.as_deref(), Some("session from 3"));
            assert_eq!(next(&mut items).await.as_deref(), Some("@3 boot"));
            assert_eq!(next(&mut items).await.as_deref(), Some("@7 ing"));
            received.end();
            assert_eq!(next(&mut items).await, None, "it ends with the port");
        });
    }

    #[test]
    fn a_later_stream_takes_the_place_of_the_one_before() {
        block_on(async {
            let received = Arc::new(Received::default());
            received.begin();
            let mut first = received.read(None);
            next(&mut first).await;
            let mut second = received.read(None);
            next(&mut second).await;
            received.push(chunk(0, b"a"));
            assert_eq!(next(&mut first).await, None);
            assert_eq!(next(&mut second).await.as_deref(), Some("@0 a"));
            drop(second);
            let cursor = Cursor { session: 1, pos: 1 };
            received.push(chunk(1, b"b"));
            let mut resumed = received.read(Some(cursor));
            assert_eq!(next(&mut resumed).await.as_deref(), Some("session from 1"));
            assert_eq!(next(&mut resumed).await.as_deref(), Some("@1 b"));
        });
    }
}
