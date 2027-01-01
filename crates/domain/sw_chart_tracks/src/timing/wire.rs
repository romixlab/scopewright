//! The edges of one signal of a bank, read chunk by chunk.

use crate::progress::Progress;
use crate::{ChartKind, EdgesTaken, NoChart};
use core::ops::Range;
use eventfull_core::TrackKindOwned;
use eventfull_store::{BankChunk, CodecError, RunReader, StoreError};
use sw_api_types::TrackId;
use sw_capture::{Tick, TickSpan};
use ww_si::Count;
use ww_tape::levels::{LevelBuf, Planes, StretchBuf};

/// Most edges a chart takes.
const EDGES_MAX: usize = 1_000_000;
/// The plane that is set for a level that is neither 0 nor 1.
const OTHER: usize = 1;

/// A signal of one wire and its edges so far.
pub(crate) struct Wire {
    signal: u32,
    span: Option<TickSpan>,
    /// Ticks of the bank's clock in a second, as a fraction.
    rate: (u64, u64),
    /// The first tick no chunk read so far covers; `None` before the first.
    covered: Option<i64>,
    /// The level after the last change read; `None` where it is not known.
    level: Option<bool>,
    /// Each edge: when, and whether it rises.
    edges: Vec<(i64, bool)>,
    /// Whether the signal has more edges than are held.
    is_cut: bool,
}

impl Wire {
    /// A read of signal `signal` of the bank `track` of `run` over `span` of its clock for a chart of `kind`, which has read
    /// nothing yet.
    pub(crate) fn new(
        run: &RunReader,
        (track, signal): (TrackId, u32),
        (kind, span): (ChartKind, Option<TickSpan>),
    ) -> Result<Self, NoChart> {
        let described = run.chain_of(track).described();
        let def = described.track_by_id(track).ok_or(NoChart::NoTrack)?;
        let TrackKindOwned::Levels(bank) = &def.kind else {
            return Err(NoChart::NoTrack);
        };
        let of = usize::try_from(signal)
            .ok()
            .and_then(|signal| bank.signals.get(signal))
            .ok_or(NoChart::Lacks(kind, "The bank has fewer signals: choose a lower channel."))?;
        if of.width.0 != 1 {
            return Err(NoChart::Lacks(kind, "This signal is a bus of several wires: choose the channel of a single wire."));
        }
        let clock = described.clocks.get(&def.clock.get()).and_then(|clock| clock.ticks_per_second());
        Ok(Self {
            signal,
            span,
            rate: clock.map_or((1, 1), |rate| rate.parts()),
            covered: None,
            level: None,
            edges: Vec::new(),
            is_cut: false,
        })
    }

    /// Reads what the bank has sealed since the last call.
    pub(crate) fn read(&mut self, run: &RunReader, track: TrackId, progress: &Progress) -> Result<(), NoChart> {
        let bank = run.bank(track)?;
        let first = bank
            .chunks()
            .partition_point(|chunk| self.covered.is_some_and(|covered| chunk.first_tick < covered));
        for (i, head) in bank.chunks().iter().enumerate().skip(first) {
            if self.is_cut || self.span.is_some_and(|span| head.first_tick >= span.end().0) {
                return Ok(());
            }
            if progress.is_stopped() {
                return Err(NoChart::Stopped);
            }
            if !self.cover(head.first_tick..head.latest_end) {
                continue;
            }
            match run.bank_chunk(&bank, i)? {
                Some(chunk) => self.take(&chunk)?,
                None => self.level = None,
            }
            progress.add(Count::new(head.count));
        }
        Ok(())
    }

    /// Goes on to the chunk over `ticks`; false where it ends before the span, so that its edges are not taken.
    fn cover(&mut self, ticks: Range<i64>) -> bool {
        let is_before = self.span.is_some_and(|span| ticks.end <= span.start().0);
        // what was between two chunks is lost: the level after it is no edge
        if is_before || self.covered != Some(ticks.start) {
            self.level = None;
        }
        self.covered = Some(ticks.end);
        !is_before
    }

    /// Takes the edges of `chunk`.
    fn take(&mut self, chunk: &BankChunk) -> Result<(), StoreError> {
        if self.level.is_none() {
            // what the signal is where its bank begins is no edge, but the change after it is one
            let mut level = LevelBuf::default();
            self.level = chunk.level_at_start(self.signal, &mut level).then(|| known(level.planes())).flatten();
        }
        let mut read = StretchBuf::default();
        for stretch in chunk.stretches(self.signal) {
            if stretch.is_gap() {
                self.level = None;
                continue;
            }
            chunk
                .changes(stretch, &mut read)
                .map_err(|error| StoreError::Codec(CodecError::LevelsRead(error)))?;
            for (i, tick) in read.ticks().iter().enumerate() {
                self.step(*tick, read.levels().part(i, 1, 1).and_then(known));
            }
        }
        Ok(())
    }

    /// The signal is at `level` from `tick` on.
    fn step(&mut self, tick: i64, level: Option<bool>) {
        let before = core::mem::replace(&mut self.level, level);
        let is_within = self.span.is_none_or(|span| span.start().0 <= tick && tick < span.end().0);
        let (Some(before), Some(after), true) = (before, level, is_within) else {
            return;
        };
        if before == after {
            return;
        }
        if self.edges.len() >= EDGES_MAX {
            self.is_cut = true;
        } else {
            self.edges.push((tick, after));
        }
    }

    /// Where the times of [Self::times] count from: the first edge, or 0 without one.
    pub(crate) fn origin(&self) -> Tick {
        Tick(self.edges.first().map_or(0, |(tick, _)| *tick))
    }

    /// The moments of the edges `taken`, in seconds from the origin.
    pub(crate) fn times(&self, taken: EdgesTaken) -> Vec<f64> {
        let (num, den) = self.rate;
        let origin = self.origin().0;
        let seconds = |tick: i64| (i128::from(tick) - i128::from(origin)) as f64 * den as f64 / num as f64;
        let is_taken = |rises: bool| match taken {
            EdgesTaken::Rising => rises,
            EdgesTaken::Falling => !rises,
            EdgesTaken::Both => true,
        };
        self.edges.iter().filter(|(_, rises)| is_taken(*rises)).map(|(tick, _)| seconds(*tick)).collect()
    }

    /// What is left out, for a person.
    pub(crate) fn notes(&self) -> Vec<String> {
        let cut = format!("The chart is of the first {EDGES_MAX} edges, the most it takes: select a shorter span for others.");
        self.is_cut.then_some(cut).into_iter().collect()
    }
}

/// The level of one wire; `None` for one that is neither 0 nor 1.
fn known(level: Planes<'_>) -> Option<bool> {
    let planes = level.by_number();
    let is_set = |plane: usize| {
        let words = planes.get(plane).copied().flatten();
        words.and_then(<[u64]>::first).is_some_and(|word| word & 1 == 1)
    };
    (!is_set(OTHER)).then(|| is_set(0))
}
