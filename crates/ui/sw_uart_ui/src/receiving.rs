//! The port's received chunks, followed on the session's runtime and taken once per frame without blocking: their bytes
//! go to the terminal, gaps are counted as lost.

use crate::request::{Refusal, Rx};
use egui::Context;
use sw_panels::window_time;
use sw_uart::port;
use sw_uart::screen::Screen;
use ve_basics::calls::im_promise::{Follow, FollowEnd};
use ve_terminal::{Report, SharedTerminal};
use wire_weaver::call::Error;
use wire_weaver::stream::Positioned;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};
use ww_uart::RxChunkOwned;

/// Most items taken in a frame; the rest come in the next one.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 256;

/// How long after the stream stopped it is opened again.
const REOPEN: Millis<u64> = Millis::new(1_000);

/// How long the stream has to stay open until the reason why it stopped before goes: longer than a try to open it
/// again takes to fail, so the reason stays while the tries go on.
const STEADY: Millis<u64> = Millis::new(2_000);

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
    /// The stream ended or failed; it is opened again at this time of the window's clock.
    Stopped(Millis<u64>),
}

/// The port's `rx` stream and what came on it.
pub(crate) struct Receiving {
    follow: Option<Follow<Rx>>,
    flow: Flow,
    /// Why the stream stopped; none once it stayed open for [STEADY].
    trouble: Option<String>,
    /// It did not open since the device has another API now.
    is_changed: bool,
    /// When the stream opened last, on the window's clock.
    opened: Millis<u64>,
    received: Bytes<u64>,
    lost: Bytes<u64>,
    /// Chunks dropped because the screen fell behind the port by a full queue.
    skipped: Count<Item, u64>,
}

impl Default for Receiving {
    fn default() -> Self {
        Self {
            follow: None,
            flow: Flow::Off,
            trouble: None,
            is_changed: false,
            opened: Millis::new(0),
            received: Bytes::new(0),
            lost: Bytes::new(0),
            skipped: Count::new(0),
        }
    }
}

impl Receiving {
    pub(crate) fn flow(&self) -> &Flow {
        &self.flow
    }

    /// Why nothing is received though the port is reached; none while the stream runs or was never refused. It stays
    /// while the stream is opened again and again.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// Bytes received and bytes lost, since the stream was opened.
    pub(crate) fn counts(&self) -> (Bytes<u64>, Bytes<u64>) {
        (self.received, self.lost)
    }

    /// Chunks dropped since the stream was opened, because the screen fell behind.
    pub(crate) fn skipped(&self) -> Count<Item, u64> {
        self.skipped
    }

    /// Whether the stream of a port that is reached should be opened now: nothing is open or on its way, and one that
    /// stopped did so [REOPEN] ago. Asks `ctx` for the frame in which that is over.
    pub(crate) fn wants_open(&self, ctx: &Context) -> bool {
        match self.flow {
            Flow::Off => true,
            Flow::Stopped(until) => {
                let left = until.saturating_sub(window_time(ctx));
                ctx.request_repaint_after(left.into());
                left == Millis::new(0)
            }
            Flow::Opening | Flow::Live | Flow::Down => false,
        }
    }

    /// Follows `follow`, the port's `rx` stream on its way.
    pub(crate) fn open(&mut self, follow: Follow<Rx>) {
        self.follow = Some(follow);
        self.flow = Flow::Opening;
    }

    /// Closes the stream: the port is no longer reached.
    pub(crate) fn close(&mut self) {
        self.follow = None;
        self.flow = Flow::Off;
        self.trouble = None;
    }

    /// Feeds `terminal` with the chunks that came since the last frame, written by `screen` with the time `now`; more than
    /// a frame takes ask for another. Gives back what the terminal answers to the device's queries.
    pub(crate) fn poll(&mut self, ctx: &Context, terminal: &SharedTerminal, (screen, now): (&mut Screen, &str)) -> Vec<u8> {
        let mut answers = Vec::new();
        let Some(follow) = self.follow.as_mut() else { return answers };
        let items = follow.take(ITEMS_PER_FRAME_MAX);
        let more = follow.has_items();
        let end = if more { None } else { follow.ended() };
        if let Some(chunks) = follow.gap() {
            self.skipped = Count::new(self.skipped.get().saturating_add(chunks));
        }
        for item in items {
            let taken = match item {
                Rx::Opened => {
                    self.flow = Flow::Live;
                    self.opened = window_time(ctx);
                    Ok(())
                }
                Rx::Item(item) => self.take(item, terminal, (&mut *screen, now)).map(|answer| answers.extend(answer)),
                Rx::Refused(Refusal { why, is_changed }) => {
                    self.is_changed |= is_changed;
                    Err(why)
                }
            };
            if let Err(why) = taken {
                self.stop(ctx, why);
                return answers;
            }
        }
        if more {
            ctx.request_repaint();
        } else if let Some(end) = end {
            self.ended(ctx, end);
        }
        self.forget_trouble(ctx);
        answers
    }

    /// Whether it did not open since the device has another API now, told once.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.is_changed)
    }

    /// Lets go of why the stream stopped before, once it stayed open for [STEADY]; asks `ctx` for the frame in which
    /// that is over.
    fn forget_trouble(&mut self, ctx: &Context) {
        if self.trouble.is_none() || self.flow != Flow::Live {
            return;
        }
        let left = self.opened.saturating_add(STEADY).saturating_sub(window_time(ctx));
        if left == Millis::new(0) {
            self.trouble = None;
        } else {
            ctx.request_repaint_after(left.into());
        }
    }

    /// Stops at the end of the receive stream, saying why it ended.
    fn ended(&mut self, ctx: &Context, end: FollowEnd) {
        match end {
            FollowEnd::Ended => self.stop(ctx, "the port's receive stream ended".to_owned()),
            FollowEnd::Lost => self.stop(ctx, "the session stopped following the port's receive stream".to_owned()),
            FollowEnd::Full(full) => self.stop(ctx, format!("the receive stream was not opened: {full}")),
        }
    }

    /// Takes one item of the stream; what the terminal answers to it.
    fn take(
        &mut self,
        item: Result<Positioned<Vec<u8>>, Error>,
        terminal: &SharedTerminal,
        (screen, now): (&mut Screen, &str),
    ) -> Result<Vec<u8>, String> {
        let mut answers = Vec::new();
        let item = item.map_err(|e| e.to_string())?;
        match item.try_map(|bytes| port::answer::<RxChunkOwned>(&bytes)).map_err(|e| e.to_string())? {
            Positioned::Item { value, .. } => {
                for report in terminal.feed(&screen.text(&value.bytes, now)) {
                    // A device gets no title, bell or clipboard: [ve_terminal::Access::DEVICE].
                    if let Report::Answer(answer) = report {
                        answers.extend(answer);
                    }
                }
                self.received = Bytes::new(self.received.get() + length(&value.bytes));
            }
            Positioned::Gap { units, .. } => self.lost = Bytes::new(self.lost.get() + units),
            Positioned::Disconnected => self.flow = Flow::Down,
            Positioned::Session(_) | Positioned::BackfillDone => self.flow = Flow::Live,
            // A kind of item this version doesn't know carries no bytes for the screen.
            _ => {}
        }
        Ok(answers)
    }

    /// Stops for the reason `why`, until [REOPEN] is over.
    fn stop(&mut self, ctx: &Context, why: String) {
        self.follow = None;
        self.flow = Flow::Stopped(window_time(ctx).saturating_add(REOPEN));
        self.trouble = Some(why);
        ctx.request_repaint_after(REOPEN.into());
    }
}

/// The length of `bytes`, which a chunk bounds by `UART_CHUNK_MAX`.
fn length(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).expect("a chunk is at most UART_CHUNK_MAX bytes")
}
