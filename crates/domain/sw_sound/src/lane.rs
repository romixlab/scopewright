//! A lane's sound: the runs of files on one track played as one, silence between them (FILE-7).

use crate::track::div_ceil;
use crate::{SoundError, TrackSound, TrackStream};
use eventfull_core::TrackId;
use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream, TICKS_PER_SECOND};
use eventfull_store::{Store, describe};
use eventfull_symphonia::{Reshape, Reshaped};
use eventfull_time::{Tick, TickSpan};
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::Sample;

/// The sound of every file's run on one track, as one: each run where it stands, silence between them.
///
/// Where two runs overlap, the one the lane draws on top plays. The sound is given at any
/// shape: each run's own is mixed and resampled to it.
#[derive(Clone, Debug)]
pub struct LaneSound {
    track: TrackId,
    /// Where each run plays, in time order; no two overlap.
    parts: Vec<Part>,
    info: AudioInfo,
    /// From the first part's start to the last one's end.
    span: TickSpan,
}

/// A run's sound and the span of the lane where it plays.
#[derive(Clone, Debug)]
struct Part {
    span: TickSpan,
    sound: TrackSound,
}

impl LaneSound {
    /// The sound of `track` in `captures`: every run the project shows that holds it as a file's sound, each where it
    /// stands on the session's clock. None where no such run holds it.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn open(captures: &Captures, track: TrackId) -> Result<Option<Self>, SoundError> {
        let sounds = sounds(captures)?;
        Ok(Self::of(
            captures.store(),
            track,
            sounds.into_iter().filter(|sound| sound.track() == track).collect(),
        ))
    }

    /// The sound of the lane that stands at `at` on the session's clock of `captures`: the first track, by its first
    /// run in the order of their ids, whose runs of files span `at`, a gap between two of them included. None where
    /// no lane stands. Where runs overlap, the one the lane draws on top plays.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn at(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        Ok(Self::all(captures)?.into_iter().find(|lane| lane.span.contains(at)))
    }

    /// The sound of the lane that starts first after `at` on the session's clock of `captures`; of lanes that start
    /// together, the first as for [Self::at]. None where no lane starts later.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn after(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        let later = Self::all(captures)?.into_iter().filter(|lane| lane.span.start() > at);
        Ok(later.min_by_key(|lane| lane.span.start()))
    }

    /// The sound of the lane that ends last at or before `at` on the session's clock of `captures`, which play backward
    /// comes to next; of lanes that end together, the first as for [Self::at]. None where no lane ends earlier.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn before(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        let earlier = Self::all(captures)?.into_iter().filter(|lane| lane.span.end() <= at);
        Ok(earlier.rev().max_by_key(|lane| lane.span.end()))
    }

    /// Every lane with sound of files, by its first run in the order of their ids.
    fn all(captures: &Captures) -> Result<Vec<Self>, SoundError> {
        let sounds = sounds(captures)?;
        let mut tracks: Vec<TrackId> = Vec::new();
        for sound in &sounds {
            if !tracks.contains(&sound.track()) {
                tracks.push(sound.track());
            }
        }
        let lane = |track| {
            let on = sounds.iter().filter(|sound| sound.track() == track).cloned().collect();
            Self::of(captures.store(), track, on)
        };
        Ok(tracks.into_iter().filter_map(lane).collect())
    }

    /// The lane of `track` in `store` holding `sounds`, stacked as the lane draws its layers; none for no sound.
    fn of(store: &Store, track: TrackId, mut sounds: Vec<TrackSound>) -> Option<Self> {
        let rate = sounds.iter().map(|sound| sound.info().rate).max()?;
        let channels = sounds.iter().map(|sound| sound.info().channels).max()?;
        let layers = store.layers(track);
        // a run the lane holds no layer of yet lies under those it does
        sounds.sort_by_key(|sound| layers.iter().position(|layer| layer.run == sound.run()).map_or(0, |at| at + 1));
        let parts = parts(sounds);
        let span = parts.iter().map(|part| part.span).reduce(TickSpan::hull)?;
        let info = AudioInfo { rate, channels, length: span.len() };
        Some(Self { track, parts, info, span })
    }

    /// Where its sound stands: from its first run's first sample to just after its last run's last.
    pub const fn span(&self) -> TickSpan {
        self.span
    }

    /// Its track.
    pub const fn track(&self) -> TrackId {
        self.track
    }
}

/// The sound of every track of a file the project shows, of the runs in the order of their ids.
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

/// Where each of `sounds`, the lowest first, plays, in time order: a higher sound over a lower one, so none overlap.
fn parts(sounds: Vec<TrackSound>) -> Vec<Part> {
    let mut parts: Vec<Part> = Vec::new();
    for sound in sounds.into_iter().rev() {
        let mut free = vec![sound.span()];
        for taken in &parts {
            free = free.into_iter().flat_map(|span| without(span, taken.span)).collect();
        }
        parts.extend(free.into_iter().map(|span| Part { span, sound: sound.clone() }));
    }
    parts.sort_by_key(|part| part.span.start());
    parts
}

/// What of `span` lies outside `taken`: none, one or two spans, none of them an instant.
fn without(span: TickSpan, taken: TickSpan) -> impl Iterator<Item = TickSpan> {
    let before = TickSpan::new(span.start(), taken.start().min(span.end()));
    let after = TickSpan::new(taken.end().max(span.start()), span.end());
    [before, after].into_iter().flatten().filter(|span| !span.is_instant())
}

impl SoundRead for LaneSound {
    type Error = SoundError;
    type Stream<'r> = LaneStream;

    /// The highest rate and the most channels of its runs.
    fn info(&self) -> &AudioInfo {
        &self.info
    }

    fn sound(&mut self, span: TickSpan, shape: SoundShape) -> Result<LaneStream, SoundError> {
        let parts = self.parts.iter().filter(|part| part.span.overlaps(span)).cloned().collect();
        let total = samples_in(span.start(), span.end(), shape).ok_or(SoundError::Span)?.get();
        Ok(LaneStream {
            parts,
            next_part: 0,
            shape,
            start: span.start(),
            total,
            next: 0,
            playing: None,
        })
    }
}

/// Samples of `shape` from `start` up to the first at or after `t`, sample 0 at `start`; none past `i64`.
fn samples_in(start: Tick, t: Tick, shape: SoundShape) -> Option<Count<Sample, i64>> {
    let ticks = i128::from(t.0) - i128::from(start.0);
    let samples = div_ceil(ticks * i128::from(shape.rate.get()), i128::from(TICKS_PER_SECOND));
    i64::try_from(samples).ok().map(Count::new)
}

/// The sound of a span of a [LaneSound], read on in order: each run's sound where it plays, silence elsewhere.
pub struct LaneStream {
    /// The parts that overlap the span, in time order.
    parts: Vec<Part>,
    /// The part to play after the one playing.
    next_part: usize,
    shape: SoundShape,
    start: Tick,
    /// Samples in the span.
    total: i64,
    /// The next sample to give, from the span's start.
    next: i64,
    /// The part playing: its sound, and the sample just after its last.
    playing: Option<(Reshaped<TrackStream>, i64)>,
}

impl core::fmt::Debug for LaneStream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LaneStream")
            .field("start", &self.start)
            .field("next", &self.next)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl LaneStream {
    /// The samples of the next part to play, from the span's start, cut to the span; none when no part is left.
    fn next_samples(&self) -> Option<(i64, i64)> {
        let part = self.parts.get(self.next_part)?;
        let at = |t| samples_in(self.start, t, self.shape).map_or(i64::MAX, Count::get);
        let from = at(part.span.start()).max(0);
        let to = at(part.span.end()).min(self.total);
        Some((from, to))
    }

    /// Starts the next part's sound at its sample `from` up to its sample `to`.
    fn begin(&mut self, from: i64, to: i64) -> Result<(), SoundError> {
        let part = self.parts.get(self.next_part).ok_or(SoundError::Span)?;
        let at = |k| self.shape.tick_of(self.start, k).ok_or(SoundError::Span);
        let span = TickSpan::new(at(from)?, at(to)?).ok_or(SoundError::Span)?;
        let stream = Reshape::new(part.sound.clone()).sound(span, self.shape)?;
        self.playing = Some((stream, to));
        self.next_part += 1;
        Ok(())
    }

    /// Fills the start of `out` with silence up to sample `to`: the values written.
    fn silence(&mut self, out: &mut [f32], to: i64) -> usize {
        let channels = usize::from(self.shape.channels.get());
        let room = i64::try_from(out.len() / channels).unwrap_or(i64::MAX);
        let n = room.min(to - self.next).max(0);
        let values = usize::try_from(n).unwrap_or(0) * channels;
        out.iter_mut().take(values).for_each(|v| *v = 0.0);
        self.next += n;
        values
    }

    /// Reads on in the part playing: the values written, 0 once it has given all it has.
    fn read_part(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        let channels = usize::from(self.shape.channels.get());
        let Some((stream, to)) = &mut self.playing else { return Ok(0) };
        let left = usize::try_from(*to - self.next).unwrap_or(0).saturating_mul(channels);
        let room = out.len().min(left);
        let Some(out) = out.get_mut(..room).filter(|out| !out.is_empty()) else {
            return Ok(0);
        };
        let values = stream.read(out)?;
        self.next += i64::try_from(values / channels).unwrap_or(i64::MAX);
        Ok(values)
    }
}

impl SoundStream for LaneStream {
    type Error = SoundError;

    fn shape(&self) -> SoundShape {
        self.shape
    }

    fn start(&self) -> Tick {
        self.start
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        while self.next < self.total {
            if self.playing.is_some() {
                let values = self.read_part(out)?;
                if values > 0 {
                    return Ok(values);
                }
                self.playing = None;
                continue;
            }
            match self.next_samples() {
                Some((_, to)) if to <= self.next => self.next_part += 1,
                Some((from, to)) if from <= self.next => self.begin(self.next, to)?,
                Some((from, _)) => return Ok(self.silence(out, from.min(self.total))),
                None => return Ok(self.silence(out, self.total)),
            }
        }
        Ok(0)
    }
}
