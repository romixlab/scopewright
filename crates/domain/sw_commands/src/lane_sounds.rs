//! The lanes of the open projects as the sound of a film (PLAT-82), and the lane a sound card records onto now, from
//! which a film takes its voice (PLAT-83).

use crate::Commands;
use crate::state::Session;
use core::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use sw_api_types::{RunId, SessionId, SessionTime, TrackId};
use sw_capture::eventfull_store::Store;
use sw_capture::{Captures, Tick, TickSpan, Ticks};
use sw_devices::SOUND_KEY_PREFIX;
use sw_sound::{LaneSound, LaneStream, SoundError, SoundRead as _, SoundShape, SoundStream as _};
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
}

/// Why `error` left a stretch silent.
fn unread(error: &SoundError) -> SoundLost {
    SoundLost::Unread(error.to_string())
}

/// A lane that is read on.
struct OpenLane {
    track: TrackId,
    sound: LaneSound,
    reading: Option<Reading>,
}

impl OpenLane {
    /// The `count` samples from `from` on, silence where the lane has no sound or none yet.
    fn read(&mut self, from: Tick, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundError> {
        let channels = usize::from(CHANNELS.get());
        let mut samples = vec![0.0; count.get() as usize * channels];
        // what a take has not recorded yet is not taken from the stream, which would pass it as silence
        let ready = self.ready(from, count).get() as usize * channels;
        let room = samples.get_mut(..ready).unwrap_or_default();
        if room.is_empty() {
            return Ok(samples);
        }
        let mut reading = match self.reading.take().filter(|reading| reading.goes_on_at(from)) {
            Some(reading) => reading,
            None => self.seek(from)?,
        };
        reading.read(room)?;
        self.reading = Some(reading);
        Ok(samples)
    }

    /// How many of the `count` samples from `from` on can be read now: all, except of a take that still records.
    fn ready(&self, from: Tick, count: Count<Sample, u32>) -> Count<Sample, u32> {
        let reached = self.sound.reach().now();
        if !reached.grows {
            return count;
        }
        let recorded = i128::from(reached.span.end().0) - i128::from(from.0);
        let samples = recorded.max(0) * i128::from(RATE.get()) / i128::from(SECOND.0);
        u32::try_from(samples).map_or(count, |samples| count.min(Count::new(samples)))
    }

    /// Reads from `from` on.
    fn seek(&mut self, from: Tick) -> Result<Reading, SoundError> {
        let span = TickSpan::new(from, Tick(from.0.saturating_add(AHEAD.0))).ok_or(SoundError::Span)?;
        Ok(Reading { stream: self.sound.sound(span, SHAPE)?, given: 0 })
    }
}

/// A lane's sound from a jump on.
struct Reading {
    stream: LaneStream,
    /// The samples it gave.
    given: i64,
}

impl Reading {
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
