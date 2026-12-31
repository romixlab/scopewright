//! The lines of a bus read as bits: which clock edge reads one, and where a transfer begins and ends.

use crate::params::{CS, MISO, MOSI, SCK, SpiParams};
use crate::transfer::{BitRead, Transfer, WordShape};
use sw_decode_api::Output;
use sw_items::spi::SpiOutcome;
use sw_lines::{Clean, Levels, LinesDecoder, Reading, Recent};

/// The window before a clock edge that data is decided over is this part of the usual half period.
const WINDOW_PART: i64 = 4;
/// Without a chip select, a transfer ends after so many usual half periods without a clock edge.
const PAUSE_HALVES: i64 = 8;

/// Where the bus is.
#[derive(Debug)]
pub(crate) struct Wire {
    params: SpiParams,
    levels: Levels,
    /// The last level of the clock that was known.
    clock: Option<bool>,
    /// The clock was unknown since: the next bit may not be the one it seems.
    doubt: bool,
    mosi: Recent,
    miso: Recent,
    open: Option<Transfer>,
    /// The last tick told.
    last: i64,
}

impl Wire {
    pub(crate) fn new(params: SpiParams) -> Self {
        Self {
            params,
            levels: Levels::default(),
            clock: None,
            doubt: false,
            mosi: Recent::default(),
            miso: Recent::default(),
            open: None,
            last: 0,
        }
    }

    fn shape(&self) -> WordShape {
        WordShape {
            bits: self.params.word.unbounded(),
            lsb_first: self.params.lsb_first,
        }
    }

    /// Whether the chip is selected in `levels`; `None` when that is not known.
    fn selects(&self, levels: Levels) -> Option<bool> {
        levels.of(CS).map(|level| level == self.params.cs_active_high)
    }

    /// The levels as they are at `at`, with nothing known of the time before.
    fn restart(&mut self, reading: &Reading, (at, levels): (i64, Levels)) {
        self.levels = levels;
        self.clock = levels.of(SCK);
        self.doubt = false;
        self.mosi.restart(at, levels.of(MOSI));
        self.miso.restart(at, levels.of(MISO));
        if reading.has(CS) && self.selects(levels) == Some(true) {
            // it was selected before anybody looked
            self.open = Some(Transfer::new(at, true));
        }
    }

    /// Ends the open transfer at `at`.
    fn end(&mut self, reading: &Reading, (at, outcome): (i64, SpiOutcome<'_>), out: &mut dyn Output) {
        if let Some(open) = self.open.take() {
            open.end((at, outcome), (self.shape(), &reading.base), out);
        }
    }

    /// How long the clock rests before a transfer without a chip select ended; `None` while that is not known.
    fn pause(&self, reading: &Reading) -> Option<i64> {
        let own = || reading.usual.map(|usual| usual.saturating_mul(PAUSE_HALVES));
        self.params.pause.map(|pause| reading.base.ticks(pause)).or_else(own)
    }

    /// Ends a transfer without a chip select once the clock rested long enough at `now`.
    fn end_at_pause(&mut self, reading: &Reading, now: i64, out: &mut dyn Output) {
        if reading.has(CS) {
            return;
        }
        let last = self.open.as_ref().and_then(Transfer::last_edge);
        if let (Some(last), Some(pause)) = (last, self.pause(reading))
            && now.saturating_sub(last) > pause
        {
            self.end(reading, (last, SpiOutcome::Done), out);
        }
    }

    fn change(&mut self, reading: &Reading, (at, levels): (i64, Levels), out: &mut dyn Output) {
        let before = core::mem::replace(&mut self.levels, levels);
        self.end_at_pause(reading, at, out);
        if reading.has(CS) {
            self.select((self.selects(before), self.selects(levels)), (reading, at), out);
        }
        self.clock_edge((before.of(SCK), levels.of(SCK)), (reading, at), out);
        self.mosi.change(at, levels.of(MOSI));
        self.miso.change(at, levels.of(MISO));
    }

    /// Chip select went from one state to another.
    fn select(&mut self, (was, is): (Option<bool>, Option<bool>), (reading, at): (&Reading, i64), out: &mut dyn Output) {
        if was == is {
            return;
        }
        match is {
            // a select out of an unknown level may have begun before
            Some(true) => self.open = Some(Transfer::new(at, was.is_none())),
            Some(false) => self.end(reading, (at, SpiOutcome::Done), out),
            None => self.end(reading, (at, SpiOutcome::Lost), out),
        }
    }

    /// The clock went from one level to another: a bit is read when that is the edge of the mode.
    fn clock_edge(&mut self, (was, is): (Option<bool>, Option<bool>), (reading, at): (&Reading, i64), out: &mut dyn Output) {
        if was == is {
            return;
        }
        let Some(is) = is else {
            self.doubt = true;
            return;
        };
        let rose = self.clock.replace(is).is_some_and(|clock| clock != is);
        if !rose || is != self.params.mode.reads_rising() {
            return;
        }
        let window = reading.usual.map_or(0, |usual| usual / WINDOW_PART);
        let doubt = core::mem::take(&mut self.doubt);
        let decide = |line: u8, recent: &Recent| reading.has(line).then(|| recent.decide(at, window).filter(|_| !doubt));
        let read = BitRead {
            at,
            mosi: decide(MOSI, &self.mosi),
            miso: decide(MISO, &self.miso),
        };
        if !reading.has(CS) && self.open.is_none() {
            self.open = Some(Transfer::new(at, false));
        }
        let shape = self.shape();
        if let Some(open) = &mut self.open {
            open.bit(read, (shape, &reading.base), out);
        }
    }
}

impl LinesDecoder for Wire {
    fn step(&mut self, reading: &Reading, step: Clean, out: &mut dyn Output) {
        match step {
            Clean::Level { at, levels } => {
                self.last = at;
                self.end(reading, (at, SpiOutcome::Lost), out);
                self.restart(reading, (at, levels));
            }
            Clean::Change { at, levels } => {
                self.last = at;
                self.change(reading, (at, levels), out);
            }
            Clean::TakenOut { .. } => {
                if let Some(open) = &mut self.open {
                    open.glitch();
                }
            }
            Clean::Gap { from, to } => {
                self.end_at_pause(reading, from, out);
                self.end(reading, (from, SpiOutcome::Lost), out);
                self.last = to;
            }
            Clean::Held { to } => {
                self.last = to;
                self.end_at_pause(reading, to, out);
            }
        }
    }

    fn finish(&mut self, reading: &Reading, out: &mut dyn Output) {
        let last = self.last;
        self.end_at_pause(reading, last, out);
        self.end(reading, (last, SpiOutcome::Lost), out);
    }
}
