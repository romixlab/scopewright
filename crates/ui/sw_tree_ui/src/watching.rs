//! The streams and properties the view watches, followed on the session's runtime and taken once per frame without blocking: their
//! items go to the watch of their place.

use crate::request::{Refusal, Watched};
use crate::state::{Answer, Last, Places};
use std::time::Duration;
use sw_tree::{Flow, Path, Watch};
use ve_basics::calls::im_promise::{Follow, FollowEnd};
use ww_si::{Count, Millis};

/// Most streams watched at once; one more is refused and the view says so.
pub(crate) const LIVE_MAX: usize = 16;

/// Most items of one stream taken in a frame; the rest come in the next one.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 256;

/// How often a frame comes while streams are watched, to keep their rates even when no item comes.
const RATE_EVERY: Millis<u32> = Millis::new(500);

/// A stream being watched.
struct Live {
    path: Path,
    /// The request that opened it: its place's last request while no other came after.
    ticket: u64,
    follow: Follow<Watched>,
}

/// The streams being watched.
#[derive(Default)]
pub(crate) struct Lives {
    live: Vec<Live>,
    /// How many streams the other parts of the view watch, the device's or its slots': they count against [LIVE_MAX].
    others: usize,
    /// One did not open since the device has another API now.
    is_changed: bool,
}

impl Lives {
    /// Watches the stream at `path` that `follow` makes, opened by the request `ticket`, in its place's watch; one
    /// watched at `path` already is closed.
    ///
    /// # Errors
    ///
    /// The reason when [`LIVE_MAX`] other streams are watched already; `follow` is not called.
    pub(crate) fn add(&mut self, path: Path, ticket: u64, follow: impl FnOnce() -> Follow<Watched>) -> Result<(), String> {
        self.live.retain(|live| live.path != path);
        if self.is_full() {
            return Err(format!("At most {LIVE_MAX} streams are watched at once; stop one first."));
        }
        self.live.push(Live { path, ticket, follow: follow() });
        Ok(())
    }

    /// Whether the stream at `path` is watched.
    pub(crate) fn is_live(&self, path: &Path) -> bool {
        self.live.iter().any(|live| &live.path == path)
    }

    /// Whether the view watches as many streams as it may.
    pub(crate) fn is_full(&self) -> bool {
        self.live.len() + self.others >= LIVE_MAX
    }

    /// Notes that the other parts of the view watch `others` streams.
    pub(crate) fn note_others(&mut self, others: usize) {
        self.others = others;
    }

    /// How many streams are watched.
    pub(crate) fn len(&self) -> usize {
        self.live.len()
    }

    /// Stops watching the stream at `path`: dropping it closes it.
    pub(crate) fn stop(&mut self, path: &Path, places: &mut Places) {
        self.live.retain(|live| &live.path != path);
        if let Some(watch) = places.entry(path).watch.as_mut() {
            watch.set(Flow::Stopped);
        }
    }

    /// Ends every stream in its watch of `places`: the device went away.
    pub(crate) fn clear(&mut self, places: &mut Places) {
        for live in self.live.drain(..) {
            if let Some(watch) = places.entry(&live.path).watch.as_mut() {
                watch.set(Flow::Ended);
            }
        }
    }

    /// Ends every stream in its watch of `places` for `why`: the module they came from left its slot.
    pub(crate) fn fail(&mut self, places: &mut Places, why: &str) {
        for live in self.live.drain(..) {
            let place = places.entry(&live.path);
            if let Some(watch) = place.watch.as_mut() {
                watch.set(Flow::Failed(why.to_owned()));
            }
            let waits = place.last.as_ref().is_some_and(|last| last.answer == Answer::Waiting);
            if waits {
                answer(&mut place.last, live.ticket, Answer::Failed(why.to_owned()));
            }
        }
    }

    /// Whether one did not open since the device has another API now, told once.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.is_changed)
    }

    /// Takes the items that came since the last frame into the watches of `places`; more than a frame takes ask
    /// `ctx` for another. While any is watched, a frame comes at least every [RATE_EVERY] to keep the rates.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, places: &mut Places) {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "seconds since start, not negative"
        )]
        let now = Millis::new((sw_across::time(ctx).max(0.0) * 1_000.0) as u64);
        if !self.live.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(u64::from(RATE_EVERY.get())));
        }
        self.live.retain_mut(|live| {
            let kept = take(live, places, &mut self.is_changed);
            if let Some(watch) = places.entry(&live.path).watch.as_mut() {
                watch.mark(now);
            }
            if kept && live.follow.has_items() {
                ctx.request_repaint();
            }
            kept
        });
    }
}

/// Takes what came on `live` into its place of `places`; false once the stream gives no more. Sets `is_changed` when it
/// did not open since the device has another API now.
fn take(live: &mut Live, places: &mut Places, is_changed: &mut bool) -> bool {
    let items = live.follow.take(ITEMS_PER_FRAME_MAX);
    let end = if live.follow.has_items() { None } else { live.follow.ended() };
    let skipped = live.follow.gap();
    let place = places.entry(&live.path);
    let watch = place.watch.get_or_insert_with(Watch::new);
    if let Some(skipped) = skipped {
        watch.skip(Count::new(skipped));
    }
    for item in items {
        match item {
            Watched::Opened(opened) => {
                watch.set(Flow::Open);
                answer(&mut place.last, live.ticket, Answer::Bytes(opened));
            }
            Watched::Item(Ok(item)) => watch.push(item),
            Watched::Item(Err(error)) => {
                watch.set(Flow::Failed(error.to_string()));
                return false;
            }
            Watched::Missed(items) => watch.skip(items),
            Watched::Refused(Refusal { why, is_changed: changed }) => {
                *is_changed |= changed;
                watch.set(Flow::Failed(why.clone()));
                answer(&mut place.last, live.ticket, Answer::Failed(why));
                return false;
            }
        }
    }
    match end {
        None => true,
        Some(end) => {
            watch.set(ended(end));
            false
        }
    }
}

/// Gives `last` the answer to the request `ticket`, unless a later request took its place.
fn answer(last: &mut Option<Last>, ticket: u64, answer: Answer) {
    if let Some(last) = last.as_mut().filter(|last| last.ticket == ticket) {
        last.answer = answer;
    }
}

/// The flow of a watch whose stream ended at `end`.
fn ended(end: FollowEnd) -> Flow {
    match end {
        FollowEnd::Ended => Flow::Ended,
        FollowEnd::Lost => Flow::Failed("the session stopped following the stream".to_owned()),
        FollowEnd::Full(full) => Flow::Failed(format!("not opened: {full}")),
    }
}
