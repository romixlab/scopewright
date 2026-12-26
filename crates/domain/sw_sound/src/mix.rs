//! A lane's sound: its track, and the tracks recorded with it as other channels of the same take, played together
//! (FILE-7, FILE-19).

use crate::lane::{Voice, VoiceStream};
use crate::reach::Reach;
use crate::{SoundError, TrackSound};
use eventfull_audio_record::Recording;
use eventfull_core::TrackId;
use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream};
use eventfull_store::{Store, describe};
use eventfull_symphonia::{Reshape, Reshaped};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Sample;

/// Most samples one read of a lane mixes, each with every channel.
const MIX_SAMPLES_MAX: Count<Sample, u16> = Count::new(1 << 12);

/// The sound of a lane, as one: every run on its track where it stands, silence between them.
///
/// Where two runs overlap, the one the lane draws on top plays. The tracks of a recording whose channels went onto a
/// track each play together, each channel on the side it was recorded from, so a stereo take sounds as it did; a track
/// left out by the [Mix] leaves its side silent and moves no other. A single track plays on every side.
///
/// The sound is given at any shape: each run's own is mixed and resampled to it.
#[derive(Clone, Debug)]
pub struct LaneSound {
    /// The track looked for first, then those that play with it.
    sides: Vec<Side>,
    info: AudioInfo,
    reach: Reach,
}

/// A track in a lane's sound.
#[derive(Clone, Debug)]
struct Side {
    voice: Voice,
    /// The channel of the lane's sound each of the track's channels plays on.
    slots: Vec<usize>,
    is_left_out: Arc<AtomicBool>,
}

/// Which tracks of a [LaneSound] are heard, chosen while it plays.
#[derive(Clone, Debug)]
pub struct Mix {
    sides: Vec<(TrackId, Arc<AtomicBool>)>,
}

impl Mix {
    /// Leaves the tracks of `out` silent and lets all others sound; whether that changed what is heard.
    ///
    /// A player hears it once it reads on: what it read ahead sounds as it was.
    pub fn leave_out(&self, out: &BTreeSet<TrackId>) -> bool {
        let mut is_changed = false;
        for (track, is_left_out) in &self.sides {
            let leave = out.contains(track);
            is_changed |= is_left_out.swap(leave, Ordering::Relaxed) != leave;
        }
        is_changed
    }
}

impl LaneSound {
    /// The sound of `track` alone in `captures`: every run the project shows that holds it as sound, each where it
    /// stands on the session's clock. None where no such run holds it.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn open(captures: &Captures, track: TrackId) -> Result<Option<Self>, SoundError> {
        let mut sounds = sounds(captures)?;
        sounds.retain(|sound| sound.track() == track);
        Ok(Self::of(captures.store(), &[track], &sounds, &BTreeMap::new()))
    }

    /// The sound of the lane that stands at `at` on the session's clock of `captures`: the first, by its first
    /// run in the order of their ids, whose runs span `at`, a gap between two of them included. None where
    /// no lane stands. Where runs overlap, the one the lane draws on top plays.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn at(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        Ok(Self::all(captures)?.into_iter().find(|lane| lane.span().contains(at)))
    }

    /// The sound of the lane that still records and holds sound up to at most `within` before `at`: a play that starts
    /// at the newest sample waits there for the next ones. None where no lane records so close to `at`.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn at_edge(captures: &Captures, at: Tick, within: Ticks) -> Result<Option<Self>, SoundError> {
        let is_near = |lane: &Self| {
            let reached = lane.reach.now();
            let end = reached.span.end();
            reached.grows && !reached.span.is_instant() && end <= at && at.0.saturating_sub(end.0) <= within.0
        };
        Ok(Self::all(captures)?.into_iter().find(is_near))
    }

    /// The sound of the lane that starts first after `at` on the session's clock of `captures`; of lanes that start
    /// together, the first as for [Self::at]. None where no lane starts later.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn after(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        let later = Self::all(captures)?.into_iter().filter(|lane| lane.span().start() > at);
        Ok(later.min_by_key(|lane| lane.span().start()))
    }

    /// The sound of the lane that ends last at or before `at` on the session's clock of `captures`, which play backward
    /// comes to next; of lanes that end together, the first as for [Self::at]. None where no lane ends earlier.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn before(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        let earlier = Self::all(captures)?.into_iter().filter(|lane| lane.span().end() <= at);
        Ok(earlier.rev().max_by_key(|lane| lane.span().end()))
    }

    /// Whether a take of sound in `captures` still records, from memory.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store does not know a run it shows.
    pub fn is_recorded(captures: &Captures) -> Result<bool, SoundError> {
        let store = captures.store();
        let state = store.project().state();
        for (run, _) in state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed) {
            let Some(place) = captures.place_of(*run).map_err(SoundError::Capture)? else {
                continue;
            };
            if store.covered(*run, place.clock).is_some() && store.described(*run)?.tracks.values().any(crate::is_sound) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Every lane with sound, by its first run in the order of their ids.
    fn all(captures: &Captures) -> Result<Vec<Self>, SoundError> {
        let (sounds, store) = (sounds(captures)?, captures.store());
        let slots = slots(store, &sounds);
        let lanes = together(&sounds).into_iter();
        Ok(lanes.filter_map(|tracks| Self::of(store, &tracks, &sounds, &slots)).collect())
    }

    /// The sound of `tracks` together, of those in `sounds`, each on its `slots`; none for no sound.
    fn of(store: &Store, tracks: &[TrackId], sounds: &[TrackSound], slots: &BTreeMap<TrackId, Vec<usize>>) -> Option<Self> {
        let side = |track: &TrackId| {
            let on = sounds.iter().filter(|sound| sound.track() == *track).cloned().collect();
            let voice = Voice::of(store, *track, on)?;
            let own = || (0..usize::from(voice.info().channels.get())).collect();
            let slots = slots.get(track).cloned().unwrap_or_else(own);
            Some(Side { voice, slots, is_left_out: Arc::default() })
        };
        let sides: Vec<Side> = tracks.iter().filter_map(side).collect();
        let rate = sides.iter().map(|side| side.voice.info().rate).max()?;
        let last = sides.iter().flat_map(|side| &side.slots).max()?;
        let channels = u16::try_from(last.saturating_add(1)).ok().and_then(NonZeroU16::new)?;
        let reach = sides.iter().map(|side| side.voice.reach().clone()).reduce(Reach::with)?;
        let reached = reach.now();
        let length = if reached.grows { None } else { reached.span.len() };
        Some(Self { sides, info: AudioInfo { rate, channels, length }, reach })
    }

    /// Where its sound stands now: from its first run's first sample to just after its last run's last, or as far as it
    /// can be played while a take on it still records.
    pub fn span(&self) -> TickSpan {
        self.reach.now().span
    }

    /// How far it reaches, to ask again while it plays.
    pub const fn reach(&self) -> &Reach {
        &self.reach
    }

    /// Which of its tracks are heard, to change while it plays.
    pub fn mix(&self) -> Mix {
        let sides = self.sides.iter().map(|side| (side.voice.track(), Arc::clone(&side.is_left_out)));
        Mix { sides: sides.collect() }
    }

    /// Its tracks, that of its first run first.
    pub fn tracks(&self) -> impl Iterator<Item = TrackId> + '_ {
        self.sides.iter().map(|side| side.voice.track())
    }

    /// Its first track.
    ///
    /// # Panics
    ///
    /// Never: a lane's sound is made of at least one track.
    pub fn track(&self) -> TrackId {
        self.tracks().next().expect("a lane's sound has a track")
    }
}

/// The sound of every track of sound the project shows, of the runs in the order of their ids.
fn sounds(captures: &Captures) -> Result<Vec<TrackSound>, SoundError> {
    let store = captures.store();
    let state = store.project().state();
    let mut sounds = Vec::new();
    for (run, _) in state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed) {
        let described = store.described(*run)?;
        for def in described.tracks.values().filter(|def| crate::is_sound(def)) {
            match TrackSound::open(captures, *run, describe::track_def_id(def)) {
                Ok(sound) => sounds.push(sound),
                Err(SoundError::NotSound(_)) => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(sounds)
}

/// The tracks of `sounds` that play together: those a run holds side by side, and those another run ties to them. In
/// the order of `sounds`, which has the tracks of a run in a row.
fn together(sounds: &[TrackSound]) -> Vec<Vec<TrackId>> {
    let mut lanes: Vec<Vec<TrackId>> = Vec::new();
    for of_run in sounds.chunk_by(|a, b| a.run() == b.run()) {
        let mut tied: Vec<TrackId> = of_run.iter().map(TrackSound::track).collect();
        let first = lanes.iter().position(|lane| lane.iter().any(|track| tied.contains(track)));
        let (ties, apart): (Vec<_>, Vec<_>) = lanes.into_iter().partition(|lane| lane.iter().any(|track| tied.contains(track)));
        // the tracks known before come first, so a lane keeps the first track it had
        let mut lane: Vec<TrackId> = ties.into_iter().flatten().collect();
        tied.retain(|track| !lane.contains(track));
        lane.append(&mut tied);
        lanes = apart;
        lanes.insert(first.unwrap_or(lanes.len()).min(lanes.len()), lane);
    }
    lanes
}

/// The channels of a lane's sound each track of a take with several plays on: its own channels' places among all the
/// take recorded, so the third and fourth input of a card are the left and the right. The newest take of a track counts.
fn slots(store: &Store, sounds: &[TrackSound]) -> BTreeMap<TrackId, Vec<usize>> {
    let mut slots = BTreeMap::new();
    for of_run in sounds.chunk_by(|a, b| a.run() == b.run()) {
        let [first, _, ..] = of_run else { continue };
        // tracks of another producer say no channels; a run that does not read says so as its sound is read
        let Ok(recording) = Recording::open(store, first.run()) else {
            continue;
        };
        let samples = &recording.tracks().samples;
        let recorded: BTreeSet<_> = samples.iter().flat_map(|on| on.channels.iter().copied()).collect();
        for on in samples {
            let place = |channel| recorded.iter().position(|recorded| recorded == channel);
            slots.insert(on.track, on.channels.iter().filter_map(place).collect());
        }
    }
    slots
}

impl SoundRead for LaneSound {
    type Error = SoundError;
    type Stream<'r> = LaneStream;

    /// The highest rate of its runs, and the channels of its tracks together.
    fn info(&self) -> &AudioInfo {
        &self.info
    }

    fn sound(&mut self, span: TickSpan, shape: SoundShape) -> Result<LaneStream, SoundError> {
        let together = Together {
            info: AudioInfo { rate: shape.rate, ..self.info },
            sides: self.sides.clone(),
        };
        Ok(LaneStream { mixed: Reshape::new(together).sound(span, shape)? })
    }
}

/// The sound of a span of a [LaneSound], read on in order.
pub struct LaneStream {
    mixed: Reshaped<TogetherStream>,
}

impl core::fmt::Debug for LaneStream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LaneStream").field("start", &SoundStream::start(self)).finish_non_exhaustive()
    }
}

impl SoundStream for LaneStream {
    type Error = SoundError;

    fn shape(&self) -> SoundShape {
        SoundStream::shape(&self.mixed)
    }

    fn start(&self) -> Tick {
        SoundStream::start(&self.mixed)
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        Ok(self.mixed.read(out)?)
    }
}

/// The tracks of a lane at one rate, side by side on the lane's own channels.
struct Together {
    sides: Vec<Side>,
    info: AudioInfo,
}

impl Together {
    /// The stream of `side` over `span` at `rate`, at the track's own channels.
    fn begin(side: &mut Side, span: TickSpan, rate: NonZeroU32) -> Result<SideStream, SoundError> {
        let channels = u16::try_from(side.slots.len()).ok().and_then(NonZeroU16::new).ok_or(SoundError::Shape)?;
        Ok(SideStream {
            stream: side.voice.sound(span, SoundShape { rate, channels })?,
            slots: side.slots.clone(),
            is_left_out: Arc::clone(&side.is_left_out),
        })
    }
}

impl SoundRead for Together {
    type Error = SoundError;
    type Stream<'r> = TogetherStream;

    fn info(&self) -> &AudioInfo {
        &self.info
    }

    fn sound(&mut self, span: TickSpan, shape: SoundShape) -> Result<TogetherStream, SoundError> {
        if shape != self.info.shape() {
            return Err(SoundError::Shape);
        }
        let sides = self.sides.iter_mut().map(|side| Self::begin(side, span, shape.rate));
        Ok(TogetherStream {
            sides: sides.collect::<Result<_, _>>()?,
            shape,
            start: span.start(),
            room: Vec::new(),
        })
    }
}

/// A track's sound on its way into the mix.
struct SideStream {
    stream: VoiceStream,
    slots: Vec<usize>,
    is_left_out: Arc<AtomicBool>,
}

/// The sound of a span of [Together].
struct TogetherStream {
    sides: Vec<SideStream>,
    shape: SoundShape,
    start: Tick,
    /// One track's samples as read.
    room: Vec<f32>,
}

impl SideStream {
    /// Reads up to `room`'s length of values: how many it gave, fewer only at its end.
    fn read_whole(&mut self, room: &mut [f32]) -> Result<usize, SoundError> {
        let mut got = 0;
        while let Some(rest) = room.get_mut(got..).filter(|rest| !rest.is_empty()) {
            let values = self.stream.read(rest)?;
            if values == 0 {
                break;
            }
            got += values;
        }
        Ok(got)
    }
}

impl SoundStream for TogetherStream {
    type Error = SoundError;

    fn shape(&self) -> SoundShape {
        self.shape
    }

    fn start(&self) -> Tick {
        self.start
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        let channels = usize::from(self.shape.channels.get());
        let samples = (out.len() / channels).min(usize::from(MIX_SAMPLES_MAX.get()));
        let (out, _) = out.split_at_mut(samples * channels);
        out.fill(0.0);
        let mut most = 0;
        for side in &mut self.sides {
            let width = side.slots.len();
            self.room.resize(samples * width, 0.0);
            // one left out is read on too, so it comes back in step with the others
            let got = side.read_whole(&mut self.room)?;
            most = most.max(got / width);
            if side.is_left_out.load(Ordering::Relaxed) {
                continue;
            }
            let read = self.room.get(..got).unwrap_or_default();
            for (sample, mixed) in read.chunks_exact(width).zip(out.chunks_exact_mut(channels)) {
                for (value, slot) in sample.iter().zip(&side.slots) {
                    if let Some(mixed) = mixed.get_mut(*slot) {
                        *mixed += *value;
                    }
                }
            }
        }
        Ok(most * channels)
    }
}
