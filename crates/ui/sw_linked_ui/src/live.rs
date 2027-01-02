//! How a tile follows data that is written while it shows: the store wakes the tile's own window as items come, so no
//! tile waits for a neighbour's frame, which another OS window may draw.

use eventfull_view::status::LaneState;
use std::time::Duration;
use sw_across::WindowId;
use sw_api_types::RunId;
use sw_api_types::ww_si::Millis;
use sw_capture::Captures;
use sw_capture::eventfull_store::{LaneTrack, Subscription};
use sw_commands::Commands;
use sw_panels::shown_name;
use ve_basics::Repainter;

/// The lanes whose recording waits for its device, each with the device and since when (REC-19); one that did not go on
/// though the device is back, with why (TL-4).
pub fn waiting(commands: &Commands) -> impl Iterator<Item = (LaneTrack, LaneState)> {
    commands.waiting_lanes().into_iter().map(|lane| {
        let state = match &lane.stuck {
            Some(stuck) => LaneState::Failed { reason: stuck.why.as_str().to_owned() },
            None => LaneState::Waiting {
                device: shown_name(&lane.device),
                since: sw_panels::clock::time_of_day(lane.since),
            },
        };
        (lane.track.into(), state)
    })
}

/// How long after a failed read a tile reads again.
pub const RETRY_AFTER: Millis<u64> = Millis::new(1_000);

/// Asks for the frame that reads again after a failed read.
pub fn retry(ctx: &egui::Context) {
    ctx.request_repaint_after(Duration::from_millis(RETRY_AFTER.get()));
}

/// Draws the window of a tile as its runs grow: at the display's rate while data comes, and not at all while none does,
/// as after a recording, whose run stays open until a save.
#[derive(Default)]
pub struct Growth {
    subscribed: Option<(WindowId, Subscription)>,
    /// Whether the store changed between the last two looks.
    grew: bool,
}

impl Growth {
    /// Whether one of `runs` in the store of `captures` is still written. The next change of the store after this wakes
    /// the window of `ctx` then.
    ///
    /// Call it in each frame before the read: what comes between the two is read in the frame it wakes.
    pub fn follow(&mut self, ctx: &egui::Context, captures: &Captures, runs: &[RunId]) -> bool {
        // a run that ended is no more among those the process writes
        let is_written = || {
            let snap = captures.store().snapshot();
            snap.is_ok_and(|snap| runs.iter().any(|run| snap.runs.contains_key(run)))
        };
        let window = WindowId::of(ctx);
        self.grew = false;
        if self.subscribed.as_ref().is_none_or(|(woken, _)| *woken != window) {
            self.subscribed = None;
            if !is_written() {
                return false;
            }
            let changes = captures.store().subscribe();
            let (wake, viewport) = (Repainter::new(ctx.clone()), ctx.viewport_id());
            changes.on_change(move || wake.repaint_of(viewport));
            self.subscribed = Some((window, changes));
            self.grew = true;
        }
        if let Some((_, changes)) = &mut self.subscribed {
            // looking arms the wake for the next change
            self.grew |= !changes.take().is_empty();
        }
        // after it: the end of a run from here on wakes the window too
        let live = is_written();
        if !live {
            // what came last is still to be read
            self.grew = true;
            self.subscribed = None;
        }
        live
    }

    /// Whether anything may have come between the last look of [Self::follow] and the one before, on any run.
    pub fn grew(&self) -> bool {
        self.grew
    }
}
