//! The port's received chunks, polled once per frame without blocking: their bytes go to the terminal, gaps are
//! counted as lost.

use std::task::{Context, Poll};
use sw_uart::port;
use sw_uart::terminal::Terminal;
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::stream::Positioned;
use ww_si::Bytes;
use ww_uart::RxChunkOwned;

/// Most items taken in a frame; the rest come in the next one.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 256;

/// Where receiving stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Flow {
    /// The port is not reached: nothing is opened.
    Off,
    /// The stream is being opened.
    Opening,
    /// Chunks arrive.
    Live,
    /// The link went down; the stream resumes by itself.
    Down,
    /// The stream ended, or failed with this reason.
    Stopped(String),
}

/// The port's `rx` stream and what came on it.
pub(crate) struct Receiving {
    items: Option<ItemStream<Positioned<Vec<u8>>>>,
    flow: Flow,
    received: Bytes<u64>,
    lost: Bytes<u64>,
}

impl Default for Receiving {
    fn default() -> Self {
        Self {
            items: None,
            flow: Flow::Off,
            received: Bytes::new(0),
            lost: Bytes::new(0),
        }
    }
}

impl Receiving {
    pub(crate) fn flow(&self) -> &Flow {
        &self.flow
    }

    /// Bytes received and bytes lost, since the stream was opened.
    pub(crate) fn counts(&self) -> (Bytes<u64>, Bytes<u64>) {
        (self.received, self.lost)
    }

    /// Whether the stream should be opened: the port is reached and nothing is open or on its way.
    pub(crate) fn wants_open(&self) -> bool {
        matches!(self.flow, Flow::Off)
    }

    pub(crate) fn opening(&mut self) {
        self.flow = Flow::Opening;
    }

    /// Takes the stream opened, or the reason it wasn't.
    pub(crate) fn opened(&mut self, opened: Result<ItemStream<Positioned<Vec<u8>>>, String>) {
        match opened {
            Ok(items) => {
                self.items = Some(items);
                self.flow = Flow::Live;
            }
            Err(why) => self.flow = Flow::Stopped(why),
        }
    }

    /// Closes the stream: the port is no longer reached.
    pub(crate) fn close(&mut self) {
        self.items = None;
        self.flow = Flow::Off;
    }

    /// Feeds `terminal` with the chunks that came since the last frame; one that waits wakes `ctx`.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, terminal: &mut Terminal) {
        let waker = ve_basics::calls::waker(ctx);
        let mut cx = Context::from_waker(&waker);
        for _ in 0..ITEMS_PER_FRAME_MAX {
            let Some(items) = self.items.as_mut() else { return };
            let item = match items.as_mut().poll_next(&mut cx) {
                Poll::Ready(Some(item)) => item,
                Poll::Ready(None) => return self.stop("the port's receive stream ended".to_owned()),
                Poll::Pending => return,
            };
            if let Err(why) = self.take(item, terminal) {
                return self.stop(why);
            }
        }
        ctx.request_repaint();
    }

    fn take(&mut self, item: Result<Positioned<Vec<u8>>, Error>, terminal: &mut Terminal) -> Result<(), String> {
        let item = item.map_err(|e| e.to_string())?;
        match item.try_map(|bytes| port::answer::<RxChunkOwned>(&bytes)).map_err(|e| e.to_string())? {
            Positioned::Item { value, .. } => {
                terminal.feed(&value.bytes);
                self.received = Bytes::new(self.received.get() + length(&value.bytes));
            }
            Positioned::Gap { units, .. } => self.lost = Bytes::new(self.lost.get() + units),
            Positioned::Disconnected => self.flow = Flow::Down,
            Positioned::Session(_) | Positioned::BackfillDone => self.flow = Flow::Live,
            // A kind of item this version doesn't know carries no bytes for the screen.
            _ => {}
        }
        Ok(())
    }

    fn stop(&mut self, why: String) {
        self.items = None;
        self.flow = Flow::Stopped(why);
    }
}

/// The length of `bytes`, which a chunk bounds by `UART_CHUNK_MAX`.
fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).expect("a chunk is at most UART_CHUNK_MAX bytes")
}
