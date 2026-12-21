//! The level bars while the card records: they follow the card's live stream at the screen's frame rate, and only
//! while they are on screen.

use crate::view::View;
use egui::{Context, Id};
use eventfull_audio_in::LevelsOwned;
use exact_units::{Millis, Nanos};
use std::time::Duration;
use sw_audio_in::Readings;
use sw_audio_in::live::{self, Watched};
use sw_audio_in::meter::Bars;
use sw_panels::Api;
use ve_basics::calls::im_promise::Follow;

/// Most windows taken in a frame; the last one counts, so a frame that came late takes all that wait.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over the ready items
const ITEMS_PER_FRAME_MAX: usize = 256;

/// How long the panel waits to follow the levels again once their stream failed; the bars follow the readings then.
const RETRY: Millis<u32> = Millis::new(2_000);

/// The bars and the stream they follow.
#[derive(Default)]
pub(crate) struct Meters {
    follow: Option<Follow<Result<LevelsOwned, String>>>,
    /// Tells that stream whether the bars are on screen.
    watched: Watched,
    /// The levels the stream brought last.
    latest: Option<LevelsOwned>,
    bars: Bars,
    /// Whether the bars still move toward their levels.
    moving: bool,
    /// The egui time they moved last.
    moved: Option<f64>,
    /// The egui time from which a stream that failed is followed again.
    retry: Option<f64>,
    /// Why the stream failed, until the panel says so; once a recording.
    failed: Option<String>,
    told: bool,
}

/// Where the bars of `role` note the frame they were drawn in.
fn drawn_id(role: &str) -> Id {
    Id::new(("audio-input-meters-drawn", role))
}

/// Notes that the bars of `role` are on screen in this frame.
pub(crate) fn note_drawn(ctx: &Context, role: &str) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| data.insert_temp(drawn_id(role), frame));
}

/// Whether the bars of `role` are on screen in this frame.
fn drawn(ctx: &Context, role: &str) -> bool {
    ctx.data(|data| data.get_temp::<u64>(drawn_id(role))) == Some(ctx.cumulative_frame_nr())
}

impl Meters {
    /// The bars of this frame, moved toward the newest levels; `None` while no stream runs, by `readings`.
    pub(crate) fn advance(&mut self, ctx: &Context, readings: Option<&Readings>) -> Option<Bars> {
        let Some(readings) = readings.filter(|readings| readings.running()) else {
            *self = Self::default();
            return None;
        };
        let now = ctx.input(|input| input.time);
        self.take(now);
        let levels = self.latest.as_ref().or(readings.levels.as_ref())?;
        let passed = Duration::try_from_secs_f64(now - self.moved.unwrap_or(now)).unwrap_or_default();
        let passed = Nanos::try_from(passed).unwrap_or_default();
        self.moving = self.bars.advance(levels, passed);
        self.moved = Some(now);
        Some(self.bars.clone())
    }

    /// Why the bars do not follow the stream, told once a recording.
    pub(crate) fn failure(&mut self) -> Option<String> {
        self.failed.take()
    }

    /// Takes the levels that came since the last frame, at egui time `now`.
    fn take(&mut self, now: f64) {
        let Some(follow) = self.follow.as_mut() else { return };
        let mut failed = None;
        for window in follow.take(ITEMS_PER_FRAME_MAX) {
            match window {
                Ok(levels) => self.latest = Some(levels),
                Err(why) => failed = Some(why),
            }
        }
        let ended = !follow.has_items() && follow.ended().is_some();
        // unseen for a while is no failure: the bars follow again once they are drawn
        if ended && failed.is_none() && !self.watched.ran_out() {
            failed = Some("the stream ended".to_owned());
        }
        if failed.is_some() || ended {
            self.retry = failed.as_ref().map(|_| now + Duration::from(RETRY).as_secs_f64());
            self.failed = failed.filter(|_| !self.told);
            self.told |= self.failed.is_some();
            (self.follow, self.latest) = (None, None);
        }
    }

    /// Once `view` is drawn: keeps the card's live stream followed while its bars are on screen, and asks for the next
    /// frame while they move.
    pub(crate) fn follow(&mut self, ctx: &Context, api: &Api, view: &View) {
        if view.bars.is_none() || !drawn(ctx, &view.role) {
            return;
        }
        self.watched.seen();
        let now = ctx.input(|input| input.time);
        if self.follow.is_none() && self.retry.is_none_or(|retry| now >= retry) {
            self.watched = Watched::default();
            let (caller, role, watched) = (sw_panels::caller(api), view.role.clone(), self.watched.clone());
            let open = move || live::levels(caller.clone(), role.clone(), watched.clone());
            self.follow = Some(Follow::spawn(api.runtime(), "audio-input.levels", open));
        }
        if self.moving {
            ctx.request_repaint();
        }
    }
}
