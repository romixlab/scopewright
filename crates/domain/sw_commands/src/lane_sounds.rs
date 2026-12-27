//! The lanes of the open projects as the sound of a film (PLAT-82), one alone or all together as the timeline plays
//! them (FILE-19), and the lane a sound card records onto now, from which a film takes its voice (PLAT-83).

use crate::Commands;
use crate::state::Session;
use core::num::{NonZeroU16, NonZeroU32};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{RunId, SessionId, SessionTime, TrackId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_devices::SOUND_KEY_PREFIX;
use sw_session_host::{Tasks as _, Threads};
use sw_sound::{
    LaneSound, LaneStream, Reach, SoundError, SoundRead as _, SoundShape, SoundStream, Spawn, TimelineMix, TimelineStream, endless_patience,
};
use sw_video::{LaneSounds, SoundLost};
use ww_si::Count;
use ww_si::units::Sample;

/// Most lanes a film keeps open to read on; the one unused for longest goes.
const LANES_OPEN_MAX: usize = 8;

/// The samples of a second of a film's sound.
const RATE: NonZeroU32 = NonZeroU32::new(48_000).expect("above 0");

/// Left and right.
const CHANNELS: NonZeroU16 = NonZeroU16::new(2).expect("above 0");

/// What a film's sound comes as.
const SHAPE: SoundShape = SoundShape { rate: RATE, channels: CHANNELS };

/// A second on the session's clock.
const SECOND: Ticks = Ticks(1_000_000_000);

/// How far ahead a lane is opened to be read on, longer than any film: a year.
const AHEAD: Ticks = Ticks(365 * 86_400 * SECOND.0);

impl Commands {
    /// The lanes of the caller's project as sound, for the one thread that writes a film.
    ///
    /// The project is the one the caller shows now. A lane it does not hold is looked for in the other open projects.
    pub fn lane_sounds(&self) -> Box<dyn LaneSounds> {
        Box::new(OpenLanes {
            commands: self.clone(),
            own: self.shown().id,
            open: Vec::new(),
            mix: None,
        })
    }

    /// The lane whose take the sound card `key` records onto now, in the caller's project before the other open ones;
    /// `None` while the card records nowhere. Of a take with a lane for each input, the first.
    pub fn take_of_card(&self, key: &str) -> Option<TrackId> {
        let card = key.strip_prefix(SOUND_KEY_PREFIX)?;
        self.projects_from(self.shown().id).into_iter().find_map(|captures| take_in(&captures, card))
    }

    /// The stores of the open projects, that of `own` first; without those that close.
    fn projects_from(&self, own: SessionId) -> Vec<Captures> {
        let mut sessions: Vec<Arc<Session>> = self.process.sessions();
        sessions.retain(|session| !session.is_closing());
        sessions.sort_by_key(|session| session.id != own);
        sessions.iter().map(|session| session.tapes().captures().clone()).collect()
    }
}

/// The lane in `captures` onto which the sound card with the endpoint `card` records now.
fn take_in(captures: &Captures, card: &str) -> Option<TrackId> {
    let store = captures.store();
    let state = store.project().state();
    let mut shown = state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed).map(|(run, _)| *run);
    let run = shown.find(|run| is_of_card(store, *run, card) && is_recording(captures, *run))?;
    sw_sound::sound_tracks(store, run).ok()?.first().map(|(track, _)| *track)
}

/// Whether `run` was recorded from the sound card with the endpoint `card`.
fn is_of_card(store: &Store, run: RunId, card: &str) -> bool {
    let record = store.run_record(run).ok();
    record.and_then(|record| sw_sound::card_of(&record)).is_some_and(|endpoint| endpoint.id == card)
}

/// Whether `run` is still written.
fn is_recording(captures: &Captures, run: RunId) -> bool {
    let place = captures.place_of(run).ok().flatten();
    place.is_some_and(|place| captures.store().covered(run, place.clock).is_some())
}

/// The lanes a film reads, each opened once and read on.
struct OpenLanes {
    commands: Commands,
    /// The project looked in first.
    own: SessionId,
    /// At most [LANES_OPEN_MAX], the one used last at the end.
    open: Vec<OpenLane>,
    /// All lanes of the first project together, once they were asked for.
    mix: Option<OpenMix>,
}

impl OpenLanes {
    /// Opens `lane` where it is found first.
    fn find(&self, lane: TrackId) -> Result<OpenLane, SoundLost> {
        let mut lost = SoundLost::Unread("no open project holds it".to_owned());
        for captures in self.commands.projects_from(self.own) {
            match LaneSound::open(&captures, lane) {
                Ok(Some(sound)) => return Ok(OpenLane { track: lane, sound, reading: None }),
                Ok(None) => {}
                Err(error) => lost = unread(&error),
            }
        }
        Err(lost)
    }

    /// `lane` with sound up to `to` where there is some: the one that is open, or opened anew where it ends before and
    /// more was recorded onto it since.
    fn take(&mut self, lane: TrackId, to: Tick) -> Result<OpenLane, SoundLost> {
        let Some(at) = self.open.iter().position(|open| open.track == lane) else {
            return self.find(lane);
        };
        let open = self.open.remove(at);
        let reached = open.sound.reach().now();
        if reached.grows || to <= reached.span.end() {
            return Ok(open);
        }
        let anew = self.find(lane)?;
        let now = anew.sound.reach().now();
        let is_longer = now.grows || now.span.end() > reached.span.end();
        Ok(if is_longer { anew } else { open })
    }

    /// Keeps `lane` open as the one used last.
    fn keep(&mut self, lane: OpenLane) {
        if self.open.len() >= LANES_OPEN_MAX {
            self.open.remove(0);
        }
        self.open.push(lane);
    }
}

impl LaneSounds for OpenLanes {
    fn samples(&mut self, lane: TrackId, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost> {
        let from = Tick(from.raw());
        let to = SHAPE.tick_of(from, i64::from(count.get()));
        let mut open = self.take(lane, to.unwrap_or(from))?;
        // one that failed is not kept: the next call opens it anew
        let samples = open.read(from, count).map_err(|error| unread(&error))?;
        self.keep(open);
        Ok(samples)
    }

    fn mixed(&mut self, left_out: &BTreeSet<TrackId>, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost> {
        let session = self.commands.process.sessions().into_iter().find(|session| session.id == self.own);
        let session = session.filter(|session| !session.is_closing());
        let session = session.ok_or_else(|| SoundLost::Unread("its project is closed".to_owned()))?;
        let captures = session.tapes().captures().clone();
        let made_of = (session.stores.load(Ordering::Acquire), captures.store().project().version());
        // one of another project's store, or that failed, is not kept
        let open = self.mix.take().filter(|open| open.made_of.0 == made_of.0);
        let mut open = open.unwrap_or(OpenMix { made_of, mix: None, reading: None });
        let from = Tick(from.raw());
        open.follow(&captures, made_of, (from, count)).map_err(|error| unread(&error))?;
        let samples = open.read(left_out, from, count).map_err(|error| unread(&error))?;
        self.mix = Some(open);
        Ok(samples)
    }
}

/// Why `error` left a stretch silent.
fn unread(error: &SoundError) -> SoundLost {
    SoundLost::Unread(error.to_string())
}

/// A lane that is read on.
struct OpenLane {
    track: TrackId,
    sound: LaneSound,
    reading: Option<Reading<LaneStream>>,
}

impl OpenLane {
    /// The `count` samples from `from` on, silence where the lane has no sound or none yet.
    fn read(&mut self, from: Tick, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundError> {
        let sound = &mut self.sound;
        let reach = sound.reach().clone();
        read_on(&mut self.reading, &reach, (from, count), |span| sound.sound(span, SHAPE))
    }
}

/// All lanes of a project together, read on.
struct OpenMix {
    /// The store and the version of the project its lanes were listed from.
    made_of: (u64, u64),
    /// None while the project has no sound.
    mix: Option<TimelineMix>,
    reading: Option<Reading<TimelineStream>>,
}

impl OpenMix {
    /// Lists the lanes of `captures`, of the project as `made_of` says, for a read of the samples `(from, count)`: again
    /// where the project changed, or a take that records reached further.
    fn follow(&mut self, captures: &Captures, made_of: (u64, u64), (from, count): (Tick, Count<Sample, u32>)) -> Result<(), SoundError> {
        let grows = self.mix.as_ref().and_then(TimelineMix::reach).is_none_or(|reach| reach.now().grows);
        if !grows && self.made_of == made_of && !LaneSound::is_recorded(captures)? {
            return Ok(());
        }
        self.made_of = made_of;
        let to = SHAPE.tick_of(from, i64::from(count.get())).unwrap_or(from);
        let lanes = TimelineMix::heard_from(LaneSound::all(captures)?, to, Ticks(to.0.saturating_sub(from.0)));
        if let Some(mix) = self.mix.as_mut().filter(|_| !lanes.is_empty()) {
            if mix.renew(lanes) {
                // the limiter read ahead without the lane that joins: opened anew, it is heard from its first sample on
                self.reading = None;
            }
            return Ok(());
        }
        let spawn: Spawn = Arc::new(|name: &str, work: Box<dyn FnOnce() + Send>| Threads.blocking(name, work));
        // a film waits for every track, so it is the same each time
        self.mix = TimelineMix::new(lanes, spawn, endless_patience());
        self.reading = None;
        Ok(())
    }

    /// The `count` samples from `from` on without the tracks `left_out`, silence where there is no sound or none yet.
    fn read(&mut self, left_out: &BTreeSet<TrackId>, from: Tick, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundError> {
        let Some((mix, reach)) = self.mix.as_mut().and_then(|mix| mix.reach().map(|reach| (mix, reach))) else {
            return Ok(silence(count));
        };
        if mix.leave_out(left_out) {
            // what was read ahead holds the tracks as they were
            self.reading = None;
        }
        read_on(&mut self.reading, &reach, (from, count), |span| mix.sound().sound(span, SHAPE))
    }
}

/// `count` silent samples.
fn silence(count: Count<Sample, u32>) -> Vec<f32> {
    vec![0.0; count.get() as usize * usize::from(CHANNELS.get())]
}

/// The `count` samples from `from` on of a sound that reaches as far as `reach`: read on from `reading` where that stands
/// there, else from the stream that `open` gives of a span. Silence where there is no sound or none yet.
fn read_on<S: SoundStream<Error = SoundError>>(
    reading: &mut Option<Reading<S>>,
    reach: &Reach,
    (from, count): (Tick, Count<Sample, u32>),
    open: impl FnOnce(TickSpan) -> Result<S, SoundError>,
) -> Result<Vec<f32>, SoundError> {
    let mut samples = silence(count);
    // what a take has not recorded yet is not taken from the stream, which would pass it as silence
    let ready = ready(reach, from, count).get() as usize * usize::from(CHANNELS.get());
    let room = samples.get_mut(..ready).unwrap_or_default();
    if room.is_empty() {
        return Ok(samples);
    }
    let mut on = match reading.take().filter(|reading| reading.goes_on_at(from)) {
        Some(on) => on,
        None => {
            let span = TickSpan::new(from, Tick(from.0.saturating_add(AHEAD.0))).ok_or(SoundError::Span)?;
            Reading { stream: open(span)?, given: 0 }
        }
    };
    on.read(room)?;
    *reading = Some(on);
    Ok(samples)
}

/// How many of the `count` samples from `from` on can be read now: all, except of a take that still records.
fn ready(reach: &Reach, from: Tick, count: Count<Sample, u32>) -> Count<Sample, u32> {
    let reached = reach.now();
    if !reached.grows {
        return count;
    }
    let recorded = i128::from(reached.span.end().0) - i128::from(from.0);
    let samples = recorded.max(0) * i128::from(RATE.get()) / i128::from(SECOND.0);
    u32::try_from(samples).map_or(count, |samples| count.min(Count::new(samples)))
}

/// A sound from a jump on.
struct Reading<S> {
    stream: S,
    /// The samples it gave.
    given: i64,
}

impl<S: SoundStream<Error = SoundError>> Reading<S> {
    /// Whether its next sample is the one at `from`: a session time is a whole nanosecond, a sample's is not.
    fn goes_on_at(&self, from: Tick) -> bool {
        let next = SHAPE.tick_of(self.stream.start(), self.given);
        next.is_some_and(|next| u128::from(next.0.abs_diff(from.0)) * 2 * u128::from(RATE.get()) < u128::from(SECOND.0.unsigned_abs()))
    }

    /// Fills `room` with its next samples; what is past its end stays as it is.
    fn read(&mut self, room: &mut [f32]) -> Result<(), SoundError> {
        let mut got = 0;
        while let Some(rest) = room.get_mut(got..).filter(|rest| !rest.is_empty()) {
            let values = self.stream.read(rest)?;
            if values == 0 {
                break;
            }
            got += values;
        }
        self.given = self.given.saturating_add(i64::try_from(got / usize::from(CHANNELS.get())).unwrap_or(i64::MAX));
        Ok(())
    }
}
