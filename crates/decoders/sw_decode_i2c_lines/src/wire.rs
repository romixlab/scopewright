//! The two lines read as starts, stops and bits.

use crate::fault::Fault;
use crate::params::{I2cParams, SCL, SDA};
use crate::transactions::{Sink, Transactions};
use sw_decode_api::Output;
use sw_lines::{Clean, Levels, LinesDecoder, Reading, Recent};
use ww_si::Nanos;

/// What an edge of SDA means while SCL is high.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Condition {
    Start,
    Stop,
}

/// Where the bus is.
#[derive(Debug)]
pub(crate) struct Wire {
    /// How long SCL has to be high on both sides of a start or stop.
    filter: Nanos<u64>,
    levels: Levels,
    /// Since when SCL is high, while it is.
    high: Option<i64>,
    /// SCL rose, and no start or stop came since: a bit once it falls.
    is_bit: bool,
    /// SDA was not known at some time since SCL rose.
    is_doubtful: bool,
    sda: Recent,
    /// A start or stop that counts once SCL stayed high for the filter's time.
    waits: Option<(i64, Condition)>,
    bus: Transactions,
    /// The last tick told.
    last: i64,
}

impl Wire {
    pub(crate) fn new(params: I2cParams) -> Self {
        Self {
            filter: params.filter,
            levels: Levels::new(0, u64::MAX),
            high: None,
            is_bit: false,
            is_doubtful: false,
            sda: Recent::default(),
            waits: None,
            bus: Transactions::default(),
            last: 0,
        }
    }

    /// The levels are `levels` at `at`, with nothing known of the time before.
    fn restart(&mut self, at: i64, levels: Levels) {
        self.levels = levels;
        self.high = (levels.of(SCL) == Some(true)).then_some(at);
        self.is_bit = false;
        self.sda.restart(at, levels.of(SDA));
    }

    /// Lets the start or stop that waits count, if there is one.
    fn settle(&mut self, sink: &mut Sink<'_>) {
        let Some((at, condition)) = self.waits.take() else { return };
        self.is_bit = false;
        match condition {
            Condition::Start => self.bus.start(at, sink),
            Condition::Stop => self.bus.stop(at, sink),
        }
    }

    /// The same once SCL stayed high for `shortest` ticks after it, at `now`.
    fn settle_until(&mut self, now: i64, shortest: i64, sink: &mut Sink<'_>) {
        if self.waits.is_some_and(|(at, _)| now.saturating_sub(at) >= shortest) {
            self.settle(sink);
        }
    }

    fn change(&mut self, (at, levels): (i64, Levels), shortest: i64, sink: &mut Sink<'_>) {
        self.settle_until(at, shortest, sink);
        let before = core::mem::replace(&mut self.levels, levels);
        match (before.of(SCL), levels.of(SCL)) {
            // both edges in one tick are data that changes with the clock
            (Some(true), Some(true)) => self.data_edge((before.of(SDA), levels.of(SDA)), at, shortest),
            (Some(false), Some(true)) => {
                self.high = Some(at);
                (self.is_bit, self.is_doubtful) = (true, false);
            }
            (Some(true), Some(false)) => self.fall(at, sink),
            (None, Some(level)) => {
                self.high = level.then_some(at);
                self.is_bit = false;
            }
            (Some(_), None) => {
                self.settle(sink);
                self.last_bit(at, sink);
                self.high = None;
                self.bus.lose_clock(at, sink);
            }
            (Some(false), Some(false)) | (None, None) => {}
        }
        self.is_doubtful |= levels.of(SDA).is_none();
        self.sda.change(at, levels.of(SDA));
    }

    /// SDA went from one level to another while SCL is high.
    fn data_edge(&mut self, (was, is): (Option<bool>, Option<bool>), at: i64, shortest: i64) {
        let condition = match (was, is) {
            (Some(true), Some(false)) => Condition::Start,
            (Some(false), Some(true)) => Condition::Stop,
            _ => return,
        };
        if self.high.is_some_and(|since| at.saturating_sub(since) >= shortest) {
            self.waits = Some((at, condition));
        }
    }

    /// SCL fell at `at`: the bit it was high for is known now.
    fn fall(&mut self, at: i64, sink: &mut Sink<'_>) {
        // SDA changed just before the clock, so that was data
        self.waits = None;
        let level = self.level_until(at);
        self.high = None;
        if core::mem::take(&mut self.is_bit) {
            self.bus.bit(level, at, sink);
        }
    }

    /// The level SDA had for most of the time from the rise of SCL to `at`; `None` when it was not known all that time.
    fn level_until(&self, at: i64) -> Option<bool> {
        let since = self.high?;
        self.sda.decide(at, at.saturating_sub(since)).filter(|_| !self.is_doubtful)
    }

    /// The clock is high at `at` and nobody sees it fall: the bit counts when it is known, so the byte it ends is kept.
    fn last_bit(&mut self, at: i64, sink: &mut Sink<'_>) {
        let level = self.level_until(at);
        if core::mem::take(&mut self.is_bit) && level.is_some() {
            self.bus.bit(level, at, sink);
        }
    }

    /// Nothing is known after `at`: what is open ends as `fault` says.
    fn lose(&mut self, at: i64, fault: Fault, sink: &mut Sink<'_>) {
        self.settle(sink);
        self.last_bit(at, sink);
        self.bus.end(at, Some(fault), sink);
        self.restart(at, Levels::new(0, u64::MAX));
    }
}

impl LinesDecoder for Wire {
    fn step(&mut self, reading: &Reading, step: Clean, out: &mut dyn Output) {
        let shortest = reading.base.ticks(self.filter);
        let mut sink = Sink { base: &reading.base, out };
        match step {
            Clean::Level { at, levels } => {
                self.lose(at, Fault::Gap, &mut sink);
                self.restart(at, levels);
                self.last = at;
            }
            Clean::Change { at, levels } => {
                self.change((at, levels), shortest, &mut sink);
                self.last = at;
            }
            // the notes count it; an item of a call has no mark for it
            Clean::TakenOut { .. } => {}
            Clean::Gap { from, to } => {
                self.lose(from, Fault::Gap, &mut sink);
                self.last = to;
            }
            Clean::Held { to } => {
                self.settle_until(to, shortest, &mut sink);
                self.last = to;
            }
        }
    }

    fn finish(&mut self, reading: &Reading, out: &mut dyn Output) {
        let mut sink = Sink { base: &reading.base, out };
        self.lose(self.last, Fault::End, &mut sink);
    }
}
