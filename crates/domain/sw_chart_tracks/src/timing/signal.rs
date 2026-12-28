//! A lane of samples held as numbers: its stretches, its level and its edges. The charts of radio signals read it too.

use crate::progress::Progress;
use crate::{EdgesTaken, NoChart, TimingSettings};
use eventfull_core::ItemsOwned;
use eventfull_dsp::Complex;
use eventfull_edges::{Detector, Direction};
use eventfull_follow::{Follower, SeriesInput, Sink};
use eventfull_store::{ChainReader, PieceSources, StoreError};
use sw_api_types::TrackId;
use sw_capture::{Tick, TickSpan};
use ve_chart::Unit;
use ve_chart_kinds::timing::TimingError;
use ww_si::Count;
use ww_si::units::Sample;
use ww_tape::{SeriesGrid, SeriesStretch, SeriesTimeline};

// spirit-level: allow(exact-units-plain-number) a bound on a list's length, compared with Vec::len
/// Most samples of a channel a chart holds: 16 MB of them, twice that of complex ones.
pub const SAMPLES_MAX: usize = 4_000_000;
/// Most edges it takes from them.
const EDGES_MAX: usize = 1_000_000;
/// Samples read between two looks whether to stop.
const READ_SAMPLES: Count<Sample, u64> = Count::new(1 << 18);
/// The share of the swing that a signal goes past its level before an edge counts.
const HYSTERESIS: f64 = 0.1;

/// The samples of one channel of a lane, read a step at a time.
pub(crate) struct Signal {
    follower: Follower,
    held: Held,
    /// Whether the lane has more samples than are held.
    is_cut: bool,
}

/// The samples read so far, in the unit of the lane.
pub(crate) struct Held {
    /// The samples, or their I.
    values: Vec<f32>,
    /// Their Q, as many; empty for real ones.
    imaginary: Vec<f32>,
    /// The stretches without a gap, in order.
    pieces: Vec<Piece>,
    /// What a value at full scale 1 is worth in the stretch being read.
    gain: f64,
    /// The input and whether its samples are bits.
    input: SeriesInput,
    is_bits: bool,
    /// The grid of the stretch being read.
    grid: Option<SeriesGrid>,
    /// The number of the sample that follows.
    next: u64,
    /// The tick the times count from.
    origin: Option<i64>,
}

/// A stretch of samples on one grid of time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    /// Its first sample in [Held::values].
    pub(crate) at: usize,
    /// The moment of that sample, in seconds from the origin.
    pub(crate) start: f64, // spirit-level: allow(C0033) seconds, in the plain numbers of a chart's columns
}

/// The level of a signal, in the unit of the lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Level {
    pub(crate) at: f64,
    pub(crate) hysteresis: f64,
    /// Whether it was found, not given.
    pub(crate) is_found: bool,
}

/// Why a read ended before the last sample.
enum Halt {
    Store(StoreError),
    Stopped,
    Full,
}

impl From<StoreError> for Halt {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}

impl Signal {
    /// A read of channel `channel` of `track` over `span` of its clock, which has read nothing yet: its samples are real.
    pub(crate) fn new<P: PieceSources>(chain: &ChainReader<P>, channel: (TrackId, u32), span: Option<TickSpan>) -> Result<Self, NoChart> {
        let signal = Self::of_any(chain, channel, span)?;
        if signal.held.is_complex() {
            return Err(NoChart::Signal(eventfull_follow::InputError::Parts));
        }
        Ok(signal)
    }

    /// As [Self::new], of complex samples too.
    pub(crate) fn of_any<P: PieceSources>(
        chain: &ChainReader<P>,
        (track, channel): (TrackId, u32),
        span: Option<TickSpan>,
    ) -> Result<Self, NoChart> {
        let input = SeriesInput::of_numbers_or_bits(chain, track, channel).map_err(NoChart::Signal)?;
        let held = Held {
            values: Vec::new(),
            imaginary: Vec::new(),
            pieces: Vec::new(),
            gain: 1.0,
            is_bits: input.is_bits(),
            grid: None,
            next: 0,
            origin: None,
            input: input.clone(),
        };
        Ok(Self { follower: Follower::over(input, span), held, is_cut: false })
    }

    /// Reads what the lane has sealed since the last call.
    pub(crate) fn read<P: PieceSources>(&mut self, chain: &ChainReader<P>, progress: &Progress) -> Result<(), NoChart> {
        if self.is_cut {
            return Ok(());
        }
        let mut taking = Taking { held: &mut self.held, progress, told: 0 };
        match self.follower.follow(chain, &mut taking, READ_SAMPLES.get()) {
            Ok(_) => Ok(()),
            Err(Halt::Full) => {
                self.is_cut = true;
                Ok(())
            }
            Err(Halt::Stopped) => Err(NoChart::Stopped),
            Err(Halt::Store(error)) => Err(error.into()),
        }
    }

    pub(crate) const fn held(&self) -> &Held {
        &self.held
    }

    pub(crate) const fn is_cut(&self) -> bool {
        self.is_cut
    }
}

/// The samples and the job that takes them.
struct Taking<'s> {
    held: &'s mut Held,
    progress: &'s Progress,
    /// Samples taken since the progress was told.
    told: u64,
}

impl Sink for Taking<'_> {
    type Error = Halt;

    fn stretch(&mut self, stretch: &SeriesStretch) {
        let held = &mut *self.held;
        if !held.is_bits {
            held.gain = 1.0 / held.input.at_full_scale(1.0, stretch.grid.scale);
        }
        // another scale alone goes on with the samples before it
        if held.grid.is_none_or(|grid| !grid.same_grid(&stretch.grid)) {
            held.grid = Some(stretch.grid);
            held.next = u64::MAX;
        }
    }

    fn restart(&mut self, first: u64) {
        self.held.restart(first);
    }

    fn real(&mut self, values: impl Iterator<Item = f32>) {
        let held = &mut *self.held;
        for value in values {
            if held.values.len() < SAMPLES_MAX {
                // a sample was read as an f32: it has no more digits
                held.values.push((f64::from(value) * held.gain) as f32);
                held.next += 1;
                self.told += 1;
            }
        }
    }

    fn complex(&mut self, values: impl Iterator<Item = Complex>) {
        let held = &mut *self.held;
        for value in values {
            if held.values.len() < SAMPLES_MAX {
                held.values.push((f64::from(value.re) * held.gain) as f32);
                held.imaginary.push((f64::from(value.im) * held.gain) as f32);
                held.next += 1;
                self.told += 1;
            }
        }
    }

    fn read(&mut self, _timeline: &SeriesTimeline) -> Result<(), Halt> {
        self.progress.add(Count::new(core::mem::take(&mut self.told)));
        if self.held.values.len() >= SAMPLES_MAX {
            return Err(Halt::Full);
        }
        if self.progress.is_stopped() {
            return Err(Halt::Stopped);
        }
        Ok(())
    }
}

impl Held {
    /// The sample that comes next is number `first`: of a new stretch, or after lost ones of this.
    fn restart(&mut self, first: u64) {
        if let Some(lost) = first.checked_sub(self.next).filter(|_| self.next != u64::MAX) {
            let room = SAMPLES_MAX - self.values.len();
            let lost = usize::try_from(lost).unwrap_or(usize::MAX).min(room);
            self.values.extend(core::iter::repeat_n(f32::NAN, lost));
            if self.is_complex() {
                self.imaginary.resize(self.values.len(), f32::NAN);
            }
        } else if let Some(grid) = self.grid {
            let origin = *self.origin.get_or_insert(grid.grid_tick);
            let ticks = i128::from(grid.grid_tick) - i128::from(origin);
            let into = first.saturating_sub(grid.grid_index) as f64 * self.step();
            self.pieces.push(Piece { at: self.values.len(), start: self.seconds(ticks) + into });
        }
        self.next = first;
    }

    /// Whether its samples have a Q.
    pub(crate) const fn is_complex(&self) -> bool {
        self.input.complex
    }

    /// From one sample to the next, in seconds.
    pub(crate) fn step(&self) -> f64 {
        let (num, den) = self.input.rate.parts();
        den as f64 / num as f64
    }

    /// The tick the times count from: 0 before the first sample.
    pub(crate) fn origin(&self) -> Tick {
        Tick(self.origin.unwrap_or(0))
    }

    // spirit-level: allow(exact-units-quantity, exact-units-plain-number) seconds, in the plain numbers of a chart's columns; the rate of the ticks is known only at run time
    /// `ticks` of its clock in seconds.
    pub(crate) fn seconds(&self, ticks: i128) -> f64 {
        let (num, den) = self.input.clock.ticks_per_second().map_or((1, 1), |rate| rate.parts());
        ticks as f64 * den as f64 / num as f64
    }

    /// The symbol of the unit of its samples; empty without one.
    pub(crate) fn symbol(&self) -> String {
        match &self.input.def.items {
            ItemsOwned::Numbers { unit: Some(unit), .. } => eventfull_field::unit_symbol(unit),
            _ => String::new(),
        }
    }

    /// The unit of its samples.
    pub(crate) fn unit(&self) -> Unit {
        Unit::new(self.symbol())
    }

    /// How many stretches without a gap are held.
    pub(crate) const fn stretches(&self) -> usize {
        self.pieces.len()
    }

    /// How many samples are held.
    pub(crate) const fn len(&self) -> usize {
        self.values.len()
    }

    // spirit-level: allow(exact-units-plain-number) a place in the list of the pieces, which a Vec takes as a usize
    /// Where the samples of piece `n` are.
    fn range(&self, n: usize) -> core::ops::Range<usize> {
        let at = |n: usize| self.pieces.get(n).map_or(self.values.len(), |piece| piece.at);
        at(n)..at(n + 1)
    }

    // spirit-level: allow(exact-units-plain-number) a place in the list of the pieces, which a Vec takes as a usize; the answer is the samples, not how many
    /// The samples of piece `n`.
    fn samples(&self, n: usize) -> &[f32] {
        self.values.get(self.range(n)).unwrap_or_default()
    }

    // spirit-level: allow(exact-units-plain-number) a place in the list of the pieces, which a Vec takes as a usize
    /// Stretch `n`, its samples and, of complex ones, their Q.
    pub(crate) fn stretch(&self, n: usize) -> Option<(Piece, &[f32], Option<&[f32]>)> {
        let imaginary = self.imaginary.get(self.range(n)).filter(|_| self.is_complex());
        Some((*self.pieces.get(n)?, self.samples(n), imaginary))
    }

    /// The longest stretch without a gap, with its samples.
    pub(crate) fn longest(&self) -> Option<(usize, Piece, &[f32])> {
        let longest = (0..self.pieces.len()).max_by_key(|n| (self.samples(*n).len(), core::cmp::Reverse(*n)))?;
        Some((longest, *self.pieces.get(longest)?, self.samples(longest)))
    }

    /// The lowest and the highest sample.
    pub(crate) fn ends(&self) -> Option<[f64; 2]> {
        let finite = self.values.iter().copied().filter(|value| value.is_finite());
        let ends = finite.fold(None, |ends: Option<[f32; 2]>, value| {
            let [low, high] = ends.unwrap_or([value; 2]);
            Some([low.min(value), high.max(value)])
        });
        ends.map(|ends| ends.map(f64::from))
    }

    /// The level its edges cross, by `settings`; `None` for bits, which have none.
    pub(crate) fn level(&self, settings: &TimingSettings) -> Result<Option<Level>, NoChart> {
        if self.is_bits {
            return Ok(None);
        }
        let [low, high] = self.ends().ok_or(NoChart::Empty)?;
        if low >= high {
            return Err(TimingError::OneLevel.into());
        }
        Ok(Some(Level {
            at: settings.threshold.unwrap_or(f64::midpoint(low, high)),
            hysteresis: settings.hysteresis.unwrap_or((high - low) * HYSTERESIS),
            is_found: settings.threshold.is_none(),
        }))
    }

    /// The moments of the edges `taken` at `level`, in seconds from the origin: of the stretch `only`, or of all.
    pub(crate) fn edges(&self, level: Option<Level>, taken: EdgesTaken, only: Option<usize>) -> Vec<f64> {
        let direction = match taken {
            EdgesTaken::Rising => Direction::Rising,
            EdgesTaken::Falling => Direction::Falling,
            EdgesTaken::Both => Direction::Both,
        };
        let step = self.step();
        let mut times = Vec::new();
        for (n, piece) in self.pieces.iter().enumerate().filter(|(n, _)| only.is_none_or(|only| only == *n)) {
            let mut detector = match level {
                Some(level) => Detector::at_level(level.at, level.hysteresis, direction),
                None => Detector::of_bits(direction),
            };
            detector.push(self.samples(n).iter().copied());
            let room = EDGES_MAX - times.len();
            times.extend(detector.found().take(room).map(|edge| piece.start + (edge.sample as f64 + edge.part) * step));
        }
        times
    }

    /// Whether so many edges were found that later ones are left out.
    pub(crate) const fn is_full(edges: usize) -> bool {
        edges >= EDGES_MAX
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_fit_each_other() {
        const { assert!(SAMPLES_MAX > EDGES_MAX) };
        assert!(Held::is_full(EDGES_MAX) && !Held::is_full(EDGES_MAX - 1));
    }
}
