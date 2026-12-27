//! Playback of recorded sound (FILE-2, FILE-19): every lane of sound of the project plays together through one player of
//! eventfull's, which owns the view's time while the playhead stands between the first sample of all lanes and the last
//! (module `playing`). A lane starts and ends at its own time; where none sounds there is silence on the same clock.
//! Before the first sample and past the last one the view's own clock goes on at the same tick. The player stays while
//! the playhead stands within the lanes; one put elsewhere lets it go.
//!
//! The lanes are listed on a thread (module `lanes`), each is read on one of its own, and the sound device opens on
//! another (module `out`): the playhead stands still until play can start.
//!
//! A take that still records plays too: play waits at its newest sample and goes on a short way behind it ([edge],
//! TL-376), and the recording never waits for it. One that begins while others play joins them.

mod edge;
mod lanes;
mod out;
mod playing;

use edge::AT_NEWEST;
use eventfull_time::ClockKey;
use eventfull_view::{PlaySource, Speed, ViewState};
use lanes::Listing;
use out::Device;
use playing::Playing;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_sound::{LaneSound, TimelineMix, Trouble};

pub(crate) use out::SoundOut;
#[cfg(feature = "test-support")]
pub use out::give_sound_out;

/// How often play looks again whether a take of sound records and other lanes joined, on the session's time.
const LOOK_AGAIN: Ticks = Ticks(500_000_000);

/// How the tracks under the playhead are heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum How {
    /// As they are, added up.
    #[default]
    Plain,
    /// Turned down now or a moment ago: together they go past full scale.
    Limited,
    /// Not yet: the mix changed, what was read before is played out and the new one is still read.
    Late,
}

/// What a frame of playback works with.
pub(crate) struct Stage<'a> {
    pub captures: &'a Captures,
    pub clock: ClockKey,
    /// The window the timeline is in, which a player wakes also after the timeline moved.
    pub window: &'a sw_panels::Home,
    pub ctx: &'a egui::Context,
    /// The run shown: play pauses at its end.
    pub run: Option<TickSpan>,
    /// The session's time.
    pub now: Tick,
    /// Whether the session records.
    pub records: bool,
}

/// The lanes play found, before their player starts.
struct Found {
    mix: TimelineMix,
    /// The playhead stands within them: they start once the device is open. Else it plays towards them.
    is_here: bool,
}

/// What the last look at the project's takes said.
#[derive(Clone, Copy)]
struct Looked {
    at: Tick,
    /// A take of sound records.
    records: bool,
    /// The project then.
    version: u64,
}

/// The panel's playback: where sound goes and the player of the lanes.
#[derive(Default)]
pub(crate) struct Playback {
    pub out: SoundOut,
    playing: Option<Playing>,
    /// The view was asked to play at the last frame: lanes are looked for only when play starts.
    asked: bool,
    /// The lanes being listed.
    listing: Option<Listing>,
    /// The lanes to play once the playhead is there and the sound device has opened.
    found: Option<Found>,
    /// The playhead stands still until play can start.
    held: bool,
    /// The tracks left silent.
    left_out: Arc<BTreeSet<TrackId>>,
    looked: Option<Looked>,
}

impl Playback {
    /// Whether the lanes' player plays.
    pub(crate) fn plays(&self) -> bool {
        self.playing.as_ref().is_some_and(Playing::plays)
    }

    /// The tracks left out of what plays now; none while no lane's player plays.
    pub(crate) fn played_without(&self) -> Option<Arc<BTreeSet<TrackId>>> {
        self.plays().then(|| Arc::clone(&self.left_out))
    }

    /// The tracks heard now.
    pub(crate) fn sounding(&self) -> BTreeSet<TrackId> {
        self.playing.as_ref().map(Playing::sounding).unwrap_or_default()
    }

    /// The tracks that should be heard now and are not, each with why.
    pub(crate) fn troubles(&self) -> BTreeMap<TrackId, Trouble> {
        self.playing.as_ref().map(Playing::troubles).unwrap_or_default()
    }

    /// How the tracks of [Self::sounding] are heard.
    pub(crate) fn how(&self) -> How {
        self.playing.as_ref().map(Playing::how).unwrap_or_default()
    }

    /// Why sound plays without a device: it did not open.
    pub(crate) fn fault(&self) -> Option<&str> {
        self.out.fault()
    }

    /// Leaves the sound of `tracks` out from the next frame on, and lets every other track sound.
    pub(crate) fn leave_out(&mut self, tracks: BTreeSet<TrackId>) {
        if *self.left_out != tracks {
            self.left_out = Arc::new(tracks);
        }
    }

    /// Whether a track is heard while a sound card's take records, which may hear it.
    pub(crate) fn heard_by_a_card(&self) -> bool {
        self.looked.is_some_and(|looked| looked.records) && !self.sounding().is_empty()
    }

    /// Lets the player go: its store was put away.
    pub(crate) fn stop(&mut self) {
        self.playing = None;
        self.listing = None;
        self.found = None;
        self.asked = false;
        self.held = false;
        self.looked = None;
    }

    /// Drives the lanes' player over `view` for this frame: lets it go when the cursor left them, set here or in a linked
    /// view, and starts one when the view was asked to play among them, or plays into them, once they are listed and the
    /// sound device is open.
    pub(crate) fn drive(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        // A cursor put in a linked view, such as another timeline, counts before the player reads it.
        view.sync();
        self.let_go(view, stage.run);
        self.began(view, stage)?;
        self.enter(view, stage)?;
        self.look_again(view, stage)?;
        self.take_listed(view, stage)?;
        self.start(view, stage)?;
        if let Some(playing) = &mut self.playing {
            playing.leave_out(&self.left_out);
        }
        self.play(view, stage)
    }

    /// Moves `view` on by the lanes' player, and over their end by the view's own clock.
    fn play(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let Some(p) = &mut self.playing else { return Ok(()) };
        let (before, until) = (*view.transport(), view.play_until());
        p.drive(view)?;
        let paused = before.playing().filter(|_| view.transport().playing().is_none());
        let Some((speed, at)) = paused.zip(view.cursor()) else {
            return Ok(());
        };
        let reverse = speed.is_reverse();
        let Some(end) = p.played_out(at, reverse) else { return Ok(()) };
        self.playing = None;
        view.transport_mut().set_source(PlaySource::Own);
        view.drive(end).map_err(|e| e.to_string())?;
        // the recorded stretch or the run may end where the lanes do
        // a stretch that recorded as play aimed for its end has none yet: it ended with the lane's take
        let stops = |stop: Tick| {
            if reverse {
                stop >= end
            } else {
                stop <= end || stop == Tick(i64::MAX)
            }
        };
        let run = stage.run.map(|run| if reverse { run.start() } else { run.end() });
        if until.is_some_and(stops) || run.is_none_or(stops) {
            return Ok(());
        }
        *view.transport_mut() = before;
        view.transport_mut().set_source(PlaySource::Own);
        if reverse {
            return Ok(());
        }
        // another take may have begun while the last one played out
        self.list(stage, false)
    }

    /// Lists the project's lanes on a thread; `holds` stops the playhead until they are there.
    fn list(&mut self, stage: &Stage<'_>, holds: bool) -> Result<(), String> {
        let repaint = stage.window.clone();
        let listing = Listing::start(stage.captures, holds, move || repaint.repaint());
        self.listing = Some(listing.map_err(|e| format!("the sound lanes are not listed: {e}"))?);
        Ok(())
    }

    /// Looks now and then whether a take of sound records while `view` plays forward, and lists the lanes again when one
    /// does or the project changed: a take that began meanwhile joins.
    fn look_again(&mut self, view: &ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let forward = view.transport().playing().is_some_and(|speed| !speed.is_reverse());
        if !self.asked || !forward {
            self.looked = None;
            return Ok(());
        }
        let before = self.looked;
        let is_fresh = |looked: Looked| (0..LOOK_AGAIN.0).contains(&stage.now.0.saturating_sub(looked.at.0));
        if before.is_some_and(is_fresh) {
            return Ok(());
        }
        let records = stage.records && LaneSound::is_recorded(stage.captures).map_err(|e| e.to_string())?;
        let version = stage.captures.store().project().version();
        self.looked = Some(Looked { at: stage.now, records, version });
        let is_changed = before.is_some_and(|before| records || before.version != version);
        if is_changed && self.listing.is_none() {
            return self.list(stage, false);
        }
        Ok(())
    }

    /// Lets the player go when the cursor of `view` left its lanes: play goes on from there, and pauses where it was put
    /// past the end of `run`.
    fn let_go(&mut self, view: &mut ViewState, run: Option<TickSpan>) {
        if self.playing.as_ref().is_some_and(|p| !p.holds(view.cursor())) {
            self.playing = None;
            self.listing = None;
            self.asked = false;
            view.transport_mut().set_source(PlaySource::Own);
            let past = |(run, at): (TickSpan, Tick)| at < run.start() || at >= run.end();
            if run.zip(view.cursor()).is_some_and(past) {
                view.transport_mut().pause();
            }
        }
    }

    /// Lists the lanes once as `view` is asked to play. A play from the end of the run starts at its start again.
    fn began(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let speed = view.transport().playing();
        let (asked, reverse) = (speed.is_some(), speed.is_some_and(Speed::is_reverse));
        // play without a cursor puts one in its first frame, and is looked at from there in the next
        let starts = view.cursor().filter(|_| asked && !self.asked);
        self.asked = asked && (self.asked || starts.is_some());
        match starts {
            // it plays on at once, and takes what came to the project meanwhile
            Some(_) if self.playing.is_some() => self.list(stage, false),
            Some(cursor) => {
                #[cfg(feature = "test-support")]
                self.out.take_given(stage.ctx);
                let again = stage.run.and_then(|run| match reverse {
                    false => (cursor >= run.end()).then_some(run.start()),
                    true => (cursor <= run.start()).then_some(run.end()),
                });
                if again.is_some() {
                    view.set_cursor(again);
                }
                self.found = None;
                self.list(stage, true)
            }
            None => Ok(()),
        }
    }

    /// Takes the lanes once they are listed: into what plays, or as what plays next from the cursor of `view`.
    fn take_listed(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let Some(lanes) = self.listing.as_ref().and_then(|listing| listing.poll(self.out.waits())) else {
            return Ok(());
        };
        self.listing = None;
        let lanes = lanes?;
        let Some(cursor) = view.cursor().filter(|_| self.asked) else {
            return Ok(());
        };
        let reverse = view.transport().playing().is_some_and(Speed::is_reverse);
        let lanes = match &mut self.playing {
            Some(playing) => match playing.renew(lanes, cursor) {
                Some(anew) => anew,
                None => return Ok(()),
            },
            // backward no sample is waited for
            None if reverse => lanes,
            None => TimelineMix::heard_from(lanes, cursor, AT_NEWEST),
        };
        if self.playing.take().is_some() {
            view.transport_mut().set_source(PlaySource::Own);
        }
        self.found = self.find(lanes, cursor, reverse);
        if self.found.is_some() {
            // it starts to open, so it is ready once the playhead is there
            self.out.device(stage.ctx);
        }
        Ok(())
    }

    /// What of `lanes` plays from `cursor` on, `reverse` or not: none where all of them lie behind it.
    fn find(&self, lanes: Vec<LaneSound>, cursor: Tick, reverse: bool) -> Option<Found> {
        let mix = TimelineMix::new(lanes, lanes::readers(), lanes::patience(self.out.waits()))?;
        let reached = mix.reach()?.now();
        let (start, end) = (reached.span.start(), reached.span.end());
        // backward from its first tick nothing is left; at the newest sample of a take, play waits for the next ones
        let is_here = if reverse {
            cursor > start && cursor < end
        } else {
            cursor >= start && (cursor < end || reached.grows)
        };
        let is_ahead = if reverse { cursor >= end } else { cursor < start };
        (is_here || is_ahead).then_some(Found { mix, is_here })
    }

    /// Takes the lanes ahead once the cursor of `view` plays into them; looks again where the cursor was put past them.
    fn enter(&mut self, view: &ViewState, stage: &Stage<'_>) -> Result<(), String> {
        if !self.asked {
            self.found = None;
        }
        let ahead = self.found.as_mut().filter(|found| !found.is_here);
        let Some((ahead, cursor)) = ahead.zip(view.cursor()) else {
            return Ok(());
        };
        let Some(span) = ahead.mix.reach().map(|reach| reach.now().span) else {
            return Ok(());
        };
        let reverse = view.transport().playing().is_some_and(Speed::is_reverse);
        let is_past = if reverse { cursor <= span.start() } else { cursor >= span.end() };
        if is_past {
            self.found = None;
            return self.list(stage, false);
        }
        ahead.is_here = span.contains(cursor);
        Ok(())
    }

    /// Starts the player of the lanes the playhead stands in, once the device is open; the playhead holds still until
    /// then, and while they are listed. A pause meanwhile drops the wait.
    fn start(&mut self, view: &mut ViewState, stage: &Stage<'_>) -> Result<(), String> {
        let is_listed = self.listing.as_ref().is_some_and(|listing| listing.holds);
        let is_here = self.found.as_ref().is_some_and(|found| found.is_here);
        if self.playing.is_none() && self.asked && (is_listed || is_here) {
            let Some(found) = self.found.take_if(|found| found.is_here && !is_listed) else {
                self.hold(view);
                return Ok(());
            };
            match self.out.device(stage.ctx) {
                Device::Opening => {
                    self.found = Some(found);
                    self.hold(view);
                }
                Device::Ready(device) => {
                    self.held = false;
                    self.playing = Playing::new(found.mix, device, &self.out, stage)?;
                }
            }
            return Ok(());
        }
        if core::mem::take(&mut self.held) && self.playing.is_none() {
            view.transport_mut().set_source(PlaySource::Own);
        }
        Ok(())
    }

    /// Stops the playhead of `view` where it is while it is asked to play.
    fn hold(&mut self, view: &mut ViewState) {
        self.held = true;
        view.transport_mut().set_source(PlaySource::Host);
    }
}
