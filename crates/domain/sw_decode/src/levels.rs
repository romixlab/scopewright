//! The levels a lane stores, read as stretches of changes. A lane stores them in one of two forms: as a series of bits, one
//! for each channel and sample ([Dense]), or as a bank of signals, each with its changes ([Banked]). [open] finds which; what
//! reads through [LevelReads] sees no difference.

use crate::banked::Banked;
use core::fmt;
use core::ops::Range;
use eventfull_signal::{JoinError, PickError, ReadError};
use eventfull_signal_store::OpenError;
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{ClockPlace, RunId, Tick, TickSpan, TrackId};
use sw_lines::Levels;
use sw_reader::{SamplePiece, SampleReader, SamplesError};
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::TrackKindOwned;

/// Why the levels of a lane do not read.
#[derive(Debug)]
pub enum LevelsError {
    /// The samples of a series of bits do not read.
    Samples(SamplesError),
    /// The track is no bank of signals, or the bank has no such signal.
    Signal(OpenError),
    /// A signal has no such wire.
    Wire(PickError),
    /// The signals make no lines together.
    Join(JoinError),
    /// The changes of a signal do not read.
    Changes(ReadError),
}

impl fmt::Display for LevelsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Samples(error) => error.fmt(f),
            Self::Signal(error) => error.fmt(f),
            Self::Wire(error) => error.fmt(f),
            Self::Join(error) => error.fmt(f),
            Self::Changes(error) => error.fmt(f),
        }
    }
}

impl core::error::Error for LevelsError {
    // its text is that of the error it holds, so the cause is the one behind that
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Samples(error) => error.source(),
            Self::Signal(error) => error.source(),
            Self::Wire(error) => error.source(),
            Self::Join(error) => error.source(),
            Self::Changes(error) => error.source(),
        }
    }
}

impl From<SamplesError> for LevelsError {
    fn from(error: SamplesError) -> Self {
        Self::Samples(error)
    }
}

impl From<OpenError> for LevelsError {
    fn from(error: OpenError) -> Self {
        Self::Signal(error)
    }
}

impl From<StoreError> for LevelsError {
    fn from(error: StoreError) -> Self {
        Self::Signal(OpenError::Store(error))
    }
}

impl From<PickError> for LevelsError {
    fn from(error: PickError) -> Self {
        Self::Wire(error)
    }
}

impl From<JoinError> for LevelsError {
    fn from(error: JoinError) -> Self {
        Self::Join(error)
    }
}

impl From<ReadError> for LevelsError {
    fn from(error: ReadError) -> Self {
        Self::Changes(error)
    }
}

/// The levels from a time on, a bit for each channel; `None` where nothing is known.
pub(crate) type State = (i64, Option<Levels>);

/// What the lanes of a decoder are read through.
pub(crate) trait LevelReads: Send {
    /// The first time that is known; `None` while nothing is.
    fn begin(&self) -> Option<i64>;

    /// The time up to which the levels are known.
    fn end(&self) -> i64;

    /// The longest time from one sample to the next; `None` where the times are exact.
    fn sampled(&self) -> Option<u64>;

    /// A time after `from` up to which at most `samples` more samples or changes lie.
    fn reach(&self, from: i64, samples: Count<Item, u64>) -> Result<i64, LevelsError>;

    /// Puts into `states` what the levels are from when on, from the time `span.0` up to but without `span.1`: a bit for each
    /// channel it was opened for, the first in bit 0. The first state is for `span.0` itself.
    fn states(&mut self, span: (i64, i64), states: &mut Vec<State>) -> Result<(), LevelsError>;

    /// How much there is before the time `to`, and in all: samples, or the ticks of a bank.
    fn held(&self, to: i64) -> (Count<Item, u64>, Count<Item, u64>);
}

/// The levels run `run` of `store` holds of `channels` of `track` now, its clock at `place` on the session's. Without a
/// channel it tells how far the track is known.
pub(crate) fn open(
    store: &Store,
    (run, track): (RunId, TrackId),
    (channels, place): (&[usize], ClockPlace),
) -> Result<Box<dyn LevelReads>, LevelsError> {
    let described = store.described(run)?;
    if let Some(TrackKindOwned::Levels(levels)) = described.track_by_id(track).map(|def| &def.kind) {
        return Ok(Box::new(Banked::open(store, (run, track), (levels, channels), place)?));
    }
    Ok(Box::new(Dense::open(store, (run, track), (channels, place))?))
}

/// A series of bits, its times in session time.
pub(crate) struct Dense {
    reader: SampleReader,
    pieces: Vec<SamplePiece>,
    buffer: Vec<bool>,
    /// The channels in use.
    channels: Vec<usize>,
}

impl Dense {
    /// The bits run `run` of `store` holds of `channels` of `track` now, its clock at `place` on the session's.
    fn open(store: &Store, (run, track): (RunId, TrackId), (channels, place): (&[usize], ClockPlace)) -> Result<Self, SamplesError> {
        let reader = SampleReader::open(store, run, track)?;
        let all = TickSpan::new(Tick(i64::MIN), Tick(i64::MAX)).expect("the longest span has a length");
        let pieces = reader.pieces(all, place)?;
        Ok(Self { reader, pieces, buffer: Vec::new(), channels: channels.to_vec() })
    }

    /// The time of sample `sample` of `piece`.
    fn at(&self, piece: &SamplePiece, sample: u64) -> i64 {
        let (num, den) = self.reader.period().parts();
        let after = u128::from(sample.saturating_sub(piece.first)) * u128::from(num);
        // a tick of the run is rounded the same way, so the times are those of the lane
        piece.start.0.saturating_add(i64::try_from(after / u128::from(den.max(1))).unwrap_or(i64::MAX))
    }

    /// The first sample of `piece` at or after `at`.
    fn first_at(&self, piece: &SamplePiece, at: i64) -> u64 {
        let (mut low, mut high) = (piece.first, piece.samples().end);
        while low < high {
            let middle = low + (high - low) / 2;
            if self.at(piece, middle) < at {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    /// Reads `samples` of `piece`, and puts each level that differs from the one before into `states`.
    fn read(&mut self, (piece, samples): (SamplePiece, Range<u64>), states: &mut Vec<State>) -> Result<(), SamplesError> {
        let lanes = self.reader.lanes().max(1);
        let mut buffer = core::mem::take(&mut self.buffer);
        let first = samples.start;
        let mut last = states.last().and_then(|(_, state)| *state);
        let read = self.reader.visit::<bool>(samples, &mut buffer, |before, values| {
            for (nth, sample) in values.chunks_exact(lanes).enumerate() {
                let bit = |(bit, channel): (usize, &usize)| u64::from(sample.get(*channel).copied().unwrap_or(false)) << bit;
                let bits = self.channels.iter().enumerate().map(bit).fold(0, |bits, bit| bits | bit);
                let levels = Levels::new(bits, 0);
                if last != Some(levels) {
                    last = Some(levels);
                    states.push((self.at(&piece, first.saturating_add((before + nth) as u64)), last));
                }
            }
        });
        self.buffer = buffer;
        read
    }
}

impl LevelReads for Dense {
    fn begin(&self) -> Option<i64> {
        self.pieces.first().map(|piece| piece.start.0)
    }

    fn end(&self) -> i64 {
        self.pieces.last().map_or(i64::MIN, |piece| piece.end.0)
    }

    fn sampled(&self) -> Option<u64> {
        let (num, den) = self.reader.period().parts();
        Some(num.div_ceil(den.max(1)))
    }

    fn reach(&self, from: i64, samples: Count<Item, u64>) -> Result<i64, LevelsError> {
        let Some(piece) = self.pieces.get(self.pieces.partition_point(|piece| piece.end.0 <= from)) else {
            return Ok(i64::MAX);
        };
        // a gap is passed at once, however long
        let next = self.first_at(piece, from).saturating_add(samples.get());
        let to = if next >= piece.samples().end {
            piece.end.0
        } else {
            self.at(piece, next)
        };
        Ok(to.max(from.saturating_add(1)))
    }

    fn states(&mut self, (from, to): (i64, i64), states: &mut Vec<State>) -> Result<(), LevelsError> {
        let first = self.pieces.partition_point(|piece| piece.end.0 <= from);
        let pieces: Vec<SamplePiece> = self.pieces.iter().skip(first).take_while(|piece| piece.start.0 < to).copied().collect();
        let mut known = from;
        for piece in pieces {
            // a new grid that goes on where the last one ended is no gap, but for a tick of rounding
            if piece.start.0.saturating_sub(known) > 1 {
                states.push((known, None));
            }
            // the level at `from` is that of the last sample before it
            let after = self.first_at(&piece, from);
            let start = if after < piece.samples().end && self.at(&piece, after) == from {
                after
            } else {
                after.saturating_sub(1).max(piece.first)
            };
            let had = states.len();
            self.read((piece, start..self.first_at(&piece, to)), states)?;
            if let Some(state) = states.get_mut(had) {
                state.0 = state.0.max(from);
            }
            known = piece.end.0;
        }
        if known < to {
            states.push((known, None));
        }
        Ok(())
    }

    fn held(&self, to: i64) -> (Count<Item, u64>, Count<Item, u64>) {
        let before = |piece: &SamplePiece| self.first_at(piece, to).saturating_sub(piece.first);
        let sum = |of: &dyn Fn(&SamplePiece) -> u64| Count::new(self.pieces.iter().map(of).fold(0_u64, u64::saturating_add));
        (sum(&before), sum(&|piece| piece.len))
    }
}
