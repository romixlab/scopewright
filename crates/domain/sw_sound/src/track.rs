//! A sound file's track read back from the store as sound, at its own rate and channels.

use crate::grid::{Grid, div_round};
use crate::widen::{Blocks, Value};
use crate::{SoundError, Stored};
use eventfull_core::{ItemsOwned, RunId, TrackId, TrackKindOwned};
use eventfull_sound::{AudioInfo, SoundRead, SoundShape, SoundStream, TICKS_PER_SECOND};
use eventfull_store::read::ChainReader;
use eventfull_store::{HeldRun, ProjectPieces, Store, describe};
use eventfull_time::{ClockKey, Tick, TickSpan, Ticks};
use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use sw_capture::Captures;
use ww_si::Count;
use ww_si::units::{Byte, Sample};
use ww_tape::{Element, ElementDesc, Ratio64, TrackDefOwned};

/// Most samples one read of a stream takes from the store, each with every channel.
const READ_SAMPLES_MAX: Count<Sample, i64> = Count::new(1 << 14);
/// Where the sound of a take that still records ends for a lane: past every tick a lane reaches.
pub(crate) const OPEN_END: Tick = Tick(i64::MAX / 2);

/// A series track of sound read back as sound: [SoundRead] at the track's own rate and channels.
///
/// Its first sample stands where the track's first sample does on the session's clock, its run placed there (FILE-13);
/// it holds the samples up to its last, as the store keeps them, times the track's scale, with silence where a take lost
/// some. Each [SoundRead::sound] opens the run anew, so it reads what the store holds then.
///
/// The sound of a take that still records has no end yet: a stream of it reads on into what is recorded meanwhile, a
/// sample still to come as silence, and ends at the take's last sample once the take ended. It only reads: the
/// recording neither waits for it nor slows down.
#[derive(Clone)]
pub struct TrackSound {
    store: Arc<Store>,
    run: RunId,
    track: TrackId,
    /// The clock its run counts, where it is placed on the session's.
    clock: Option<ClockKey>,
    /// The ticks to add to a tick of its run to place it on the session's clock.
    shift: Ticks,
    info: AudioInfo,
    /// Its first sample on the session's clock.
    first: Tick,
    /// From its first sample to just after its last, on the session's clock; of a take that still records, the last as
    /// it was opened.
    span: TickSpan,
    /// Where its samples stand, as it was opened.
    grid: Arc<Grid>,
    /// Its take still recorded as it was opened.
    records: bool,
    stored: Stored,
    scale: f64,
}

impl core::fmt::Debug for TrackSound {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TrackSound")
            .field("run", &self.run)
            .field("track", &self.track)
            .field("info", &self.info)
            .field("first", &self.first)
            .finish_non_exhaustive()
    }
}

impl TrackSound {
    /// The sound of series track `track` of run `run` in `captures`, placed on the session's clock.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] for a track that is not a series of 16 or 32-bit integers or floats on a grid of a
    /// whole number of samples a second, or one with no samples; [SoundError::Store] when the store refuses a read.
    pub fn open(captures: &Captures, run: RunId, track: TrackId) -> Result<Self, SoundError> {
        let place = captures.place_of(run).map_err(SoundError::Capture)?;
        let (clock, shift) = place.map_or((None, Ticks(0)), |place| (Some(place.clock), place.shift));
        let store = Arc::clone(captures.store());
        let described = store.described(run)?;
        let def = described
            .tracks
            .values()
            .find(|def| describe::track_def_id(def) == track)
            .ok_or(SoundError::NotSound("no such track in the run"))?;
        let Layout { stored, shape, scale } = Layout::of(def)?;
        // asked before the read: a take that ends between the two is read whole at the next
        let records = clock.and_then(|clock| store.covered(run, clock)).is_some();
        let grid = Grid::of(&store.read_run(run)?, track, shape.rate, None)?;
        let span = span_of(&grid, shift, shape)?;
        let length = if records { None } else { span.len() };
        Ok(Self {
            store,
            run,
            track,
            clock,
            shift,
            info: AudioInfo { rate: shape.rate, channels: shape.channels, length },
            first: span.start(),
            span,
            grid: Arc::new(grid),
            records,
            stored,
            scale,
        })
    }

    /// The sound of a file that stands at `at` on the session's clock of `captures`: the first track of
    /// sound ([crate::is_sound]), of the runs the project shows in the order of their ids, whose span holds `at`. None where no file's
    /// sound stands.
    ///
    /// # Errors
    ///
    /// [SoundError::Store] when the store refuses a read.
    pub fn at(captures: &Captures, at: Tick) -> Result<Option<Self>, SoundError> {
        let store = captures.store();
        let state = store.project().state();
        for (run, _) in state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed) {
            let described = store.described(*run)?;
            for def in described.tracks.values().filter(|def| crate::is_sound(def)) {
                match Self::open(captures, *run, describe::track_def_id(def)) {
                    Ok(sound) if sound.span.contains(at) => return Ok(Some(sound)),
                    Ok(_) | Err(SoundError::NotSound(_)) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(None)
    }

    /// Where its sound stands on the session's clock: from its first sample to just after its last; of a take that still
    /// records, the last as it was opened.
    pub const fn span(&self) -> TickSpan {
        self.span
    }

    /// Whether its take still recorded as it was opened.
    pub const fn records(&self) -> bool {
        self.records
    }

    /// Where a lane plays it: its span, without an end where its take still records.
    pub(crate) fn plays(&self) -> TickSpan {
        let open = TickSpan::new(self.first, OPEN_END).filter(|_| self.records);
        open.unwrap_or(self.span)
    }

    /// Its samples a second.
    pub(crate) const fn rate(&self) -> NonZeroU32 {
        self.info.rate
    }

    /// The tick on the session's clock up to which its take is written, from memory; none once the take ended.
    pub(crate) fn newest(&self) -> Option<Tick> {
        let written = self.clock.and_then(|clock| self.store.covered(self.run, clock))?;
        Some(Tick(written.0.saturating_add(self.shift.0)))
    }

    /// Just after its last sample as the store holds it now, on the session's clock.
    pub(crate) fn read_end(&self) -> Result<Tick, SoundError> {
        let grid = self.read_grid(&self.store.read_run(self.run)?)?;
        self.info.shape().tick_of(self.first, grid.end()).ok_or(SoundError::Span)
    }

    /// Where its samples stand in `held`, counted from its first as it was opened.
    fn read_grid(&self, held: &HeldRun) -> Result<Grid, SoundError> {
        Grid::of(held, self.track, self.info.rate, Some(self.grid.origin()))
    }

    /// The run that holds its track.
    pub const fn run(&self) -> RunId {
        self.run
    }

    /// Its track.
    pub const fn track(&self) -> TrackId {
        self.track
    }

    /// How its track stores a sample: a file placed onto the track is written so (FILE-4).
    pub const fn stored(&self) -> Stored {
        self.stored
    }

    /// Its samples, each with every channel.
    pub fn samples(&self) -> Count<Sample, u64> {
        let items = self.grid.items();
        Count::new(items.end.saturating_sub(items.start))
    }

    /// Bytes its samples take stored as `stored` (FILE-10).
    pub fn bytes_as(&self, stored: Stored) -> Count<Byte, u64> {
        let values = self.samples().get().saturating_mul(u64::from(self.info.channels.get()));
        Count::new(values.saturating_mul(stored.width()))
    }

    /// Its samples as its track stores them, block by block from its first (FILE-10).
    pub(crate) fn blocks(&self) -> Result<StoredBlocks, SoundError> {
        Ok(StoredBlocks {
            held: self.store.read_run(self.run)?,
            track: self.track,
            base: self.grid.items().start,
            channels: usize::from(self.info.channels.get()),
            next: 0,
            end: self.samples().get(),
        })
    }
}

/// The samples of a [TrackSound] as its track stores them, block by block from its first; a sample the store lacks
/// reads as 0.
pub(crate) struct StoredBlocks {
    held: HeldRun,
    track: TrackId,
    /// The item number of the track's first sample.
    base: u64,
    channels: usize,
    /// The next sample to give, from the track's first.
    next: u64,
    /// Just after the track's last sample.
    end: u64,
}

impl<T: Value> Blocks<T> for StoredBlocks {
    fn next_block(&mut self, out: &mut Vec<T>) -> Result<Option<u64>, SoundError> {
        out.clear();
        if self.next >= self.end {
            return Ok(None);
        }
        let first = self.next;
        let block = u64::try_from(READ_SAMPLES_MAX.get()).unwrap_or(1);
        let last = first.saturating_add(block).min(self.end);
        let samples = usize::try_from(last - first).unwrap_or(0);
        out.resize(samples.saturating_mul(self.channels), T::default());
        let from = first.saturating_add(self.base);
        let read = chain(&self.held, self.track).samples::<T>(self.track, Some(from..last.saturating_add(self.base)))?;
        for run in read.runs {
            let at = usize::try_from(run.first_index.saturating_sub(from)).unwrap_or(usize::MAX);
            for (slot, value) in out.iter_mut().skip(at.saturating_mul(self.channels)).zip(run.values) {
                *slot = value;
            }
        }
        self.next = last;
        Ok(Some(first))
    }
}

/// The track a sound file wrote on `run`, and the name of its file; `None` when `run` holds no sound track (FILE-2).
///
/// # Errors
///
/// [SoundError::Store] when the store refuses the read.
pub fn sound_track(store: &Store, run: RunId) -> Result<Option<(TrackId, String)>, SoundError> {
    Ok(sound_tracks(store, run)?.into_iter().next())
}

/// The tracks of sound on `run`, each with the name of its file, empty for a take's: a take whose channels have a
/// track each holds several (TL-296).
///
/// # Errors
///
/// [SoundError::Store] when the store refuses the read.
pub fn sound_tracks(store: &Store, run: RunId) -> Result<Vec<(TrackId, String)>, SoundError> {
    let described = store.described(run)?;
    let sounds = described.tracks.values().filter(|def| crate::is_sound(def));
    let file = |def: &TrackDefOwned| def.dimensions.iter().find(|d| d.name == crate::FILE).map_or_else(String::new, |d| d.value.clone());
    Ok(sounds.map(|def| (describe::track_def_id(def), file(def))).collect())
}

/// The tracks of `captures` that sound when its timeline plays, each with a run it is on: those of sound at a whole
/// rate, on any run the project shows. It reads what each run says of itself, from memory once it was read.
///
/// # Errors
///
/// [SoundError::Store] when the store refuses the read.
pub fn sounding_tracks(captures: &Captures) -> Result<BTreeMap<TrackId, RunId>, SoundError> {
    let store = captures.store();
    let state = store.project().state();
    let mut tracks = BTreeMap::new();
    for (run, _) in state.runs.iter().filter(|(_, run)| !run.hidden && !run.removed) {
        let described = store.described(*run)?;
        let sounds = described.tracks.values().filter(|def| crate::is_sound(def) && Layout::of(def).is_ok());
        for def in sounds {
            tracks.entry(describe::track_def_id(def)).or_insert(*run);
        }
    }
    Ok(tracks)
}

/// How a series track holds sound: its values, its rate and channels, and what a stored number is worth.
struct Layout {
    stored: Stored,
    shape: SoundShape,
    scale: f64,
}

impl Layout {
    /// The layout of the track `def` defines.
    fn of(def: &TrackDefOwned) -> Result<Self, SoundError> {
        let TrackKindOwned::Series(grid) = &def.kind else {
            return Err(SoundError::NotSound("not a series"));
        };
        let ItemsOwned::Numbers { element, .. } = &def.items else {
            return Err(SoundError::NotSound("its samples are no numbers"));
        };
        let stored = [Stored::I16, Stored::I32, Stored::F32, Stored::F64]
            .into_iter()
            .find(|stored| ElementDesc::of(Element::of_scalar(stored.scalar())) == *element)
            .ok_or(SoundError::NotSound("its samples are neither 16 nor 32-bit integers nor 32 or 64-bit floats"))?;
        let channels = u16::try_from(grid.channels.0).ok().and_then(NonZeroU16::new);
        let channels = channels.ok_or(SoundError::NotSound("its channels are more than a sound has"))?;
        let rate = rate_of(grid.period).ok_or(SoundError::NotSound("its rate is no whole number of hertz"))?;
        Ok(Self {
            stored,
            shape: SoundShape { rate, channels },
            scale: grid.scale.to_f64(),
        })
    }
}

/// From the first sample of `grid` to just after its last at `shape`, its run's ticks moved by `shift`.
fn span_of(grid: &Grid, shift: Ticks, shape: SoundShape) -> Result<TickSpan, SoundError> {
    let first = grid.origin().0.checked_add(shift.0).map(Tick);
    let first = first.ok_or(SoundError::NotSound("it starts past the clock's ticks"))?;
    let end = shape.tick_of(first, grid.end()).ok_or(SoundError::NotSound("it ends past the clock's ticks"))?;
    TickSpan::new(first, end).ok_or(SoundError::NotSound("it ends before it starts"))
}

/// The rate of a grid of `period` ticks a sample, when it is a whole number of samples a second.
fn rate_of(period: Ratio64) -> Option<NonZeroU32> {
    let second = Ratio64::new(u64::try_from(TICKS_PER_SECOND).ok()?, 1)?;
    let (rate, whole) = second.checked_div(period)?.parts();
    if whole != 1 {
        return None;
    }
    u32::try_from(rate).ok().and_then(NonZeroU32::new)
}

/// The chain of `held` that holds `track`'s samples: its stream file, else the run's own chain.
pub(crate) fn chain(held: &HeldRun, track: TrackId) -> &ChainReader<ProjectPieces> {
    held.streams.get(&track).unwrap_or(&held.events)
}

/// `a / b` rounded up, for `b` above 0.
pub(crate) const fn div_ceil(a: i128, b: i128) -> i128 {
    -(-a).div_euclid(b)
}

impl SoundRead for TrackSound {
    type Error = SoundError;
    type Stream<'r> = TrackStream;

    fn info(&self) -> &AudioInfo {
        &self.info
    }

    /// The samples from the one nearest `span`'s start to the last before its end or the track's, with silence
    /// before the track's first; of a take that still records, on to `span`'s end. Only the track's own shape is given.
    fn sound(&mut self, span: TickSpan, shape: SoundShape) -> Result<TrackStream, SoundError> {
        if shape != self.info.shape() {
            return Err(SoundError::Shape);
        }
        let rate = i128::from(shape.rate.get());
        let index = |t: Tick| (i128::from(t.0) - i128::from(self.first.0)) * rate;
        let from = div_round(index(span.start()), i128::from(TICKS_PER_SECOND));
        let to = div_ceil(index(span.end()), i128::from(TICKS_PER_SECOND));
        let next = i64::try_from(from).ok().ok_or(SoundError::Span)?;
        let end = i64::try_from(to.max(from)).ok().ok_or(SoundError::Span)?;
        let start = shape.tick_of(self.first, next).ok_or(SoundError::Span)?;
        let records = self.records && self.newest().is_some();
        let held = self.store.read_run(self.run)?;
        // a take that recorded as it was opened holds more by now
        let grid = if self.records {
            Arc::new(self.read_grid(&held)?)
        } else {
            Arc::clone(&self.grid)
        };
        Ok(TrackStream { sound: self.clone(), held, grid, records, start, next, end })
    }
}

/// The samples of a span of a [TrackSound], read on in order.
pub struct TrackStream {
    sound: TrackSound,
    held: HeldRun,
    /// Where the samples of `held` stand.
    grid: Arc<Grid>,
    /// The take still recorded at the last read of the run.
    records: bool,
    start: Tick,
    /// The next sample, from the track's first; below 0 is silence before it.
    next: i64,
    /// Just after the last sample asked for.
    end: i64,
}

impl core::fmt::Debug for TrackStream {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TrackStream")
            .field("track", &self.sound.track)
            .field("next", &self.next)
            .field("end", &self.end)
            .finish_non_exhaustive()
    }
}

impl TrackStream {
    /// Reads on in the run of a take that recorded at the last read.
    fn read_on(&mut self) -> Result<(), SoundError> {
        self.records = self.sound.newest().is_some();
        let store = &self.sound.store;
        // the chains of a run closed meanwhile are read anew, without the frames its writer held
        if !self.records || store.refresh_held(&mut self.held).failed.is_some() {
            self.held = store.read_run(self.sound.run)?;
        }
        self.grid = Arc::new(self.sound.read_grid(&self.held)?);
        Ok(())
    }

    /// Samples left to give: up to the end asked for, and of a closed run to its last sample.
    fn left(&self) -> i64 {
        let end = if self.records { self.end } else { self.end.min(self.grid.end()) };
        end.saturating_sub(self.next)
    }

    /// Puts the samples at the places `from..to`, counted from the track's first, as floats, in `out` from its start;
    /// a sample the store lacks stays as `out` held it.
    fn fill(&self, from: i64, to: i64, out: &mut [f32]) -> Result<(), SoundError> {
        match self.sound.stored {
            Stored::I16 => self.fill_as::<i16>(from, to, out, f64::from),
            Stored::I32 => self.fill_as::<i32>(from, to, out, f64::from),
            Stored::F32 => self.fill_as::<f32>(from, to, out, f64::from),
            Stored::F64 => self.fill_as::<f64>(from, to, out, core::convert::identity),
        }
    }

    fn fill_as<T: ww_tape::Sample>(&self, from: i64, to: i64, out: &mut [f32], wide: impl Fn(T) -> f64) -> Result<(), SoundError> {
        let channels = u64::from(self.sound.info.channels.get());
        for piece in self.grid.pieces(from, to) {
            let before = piece.at.abs_diff(from);
            let first = piece.items.start;
            let read = chain(&self.held, self.sound.track).samples::<T>(self.sound.track, Some(piece.items))?;
            for run in read.runs {
                let at = run.first_index.saturating_sub(first).saturating_add(before).saturating_mul(channels);
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                for (o, v) in out.iter_mut().skip(at).zip(run.values) {
                    #[expect(clippy::cast_possible_truncation, reason = "sound plays as f32")]
                    let value = (wide(v) * self.sound.scale) as f32;
                    *o = value;
                }
            }
        }
        Ok(())
    }
}

impl SoundStream for TrackStream {
    type Error = SoundError;

    fn shape(&self) -> SoundShape {
        self.sound.info.shape()
    }

    fn start(&self) -> Tick {
        self.start
    }

    fn read(&mut self, out: &mut [f32]) -> Result<usize, SoundError> {
        let channels = usize::from(self.sound.info.channels.get());
        let room = i64::try_from(out.len() / channels).unwrap_or(i64::MAX).min(READ_SAMPLES_MAX.get());
        if self.records && self.next.saturating_add(room.min(self.left())) > self.grid.end() {
            self.read_on()?;
        }
        let n = room.min(self.left());
        if n <= 0 {
            return Ok(0);
        }
        let values = usize::try_from(n).unwrap_or(0) * channels;
        let (out, _) = out.split_at_mut(values);
        out.fill(0.0);
        let (from, to) = (self.next.max(0), self.next + n);
        if from < to {
            let skip = usize::try_from(from - self.next).unwrap_or(0) * channels;
            self.fill(from, to, out.get_mut(skip..).unwrap_or_default())?;
        }
        self.next += n;
        Ok(values)
    }
}
