//! What stands before every decoder of lines: how long a pulse has to be is found, and shorter ones are taken out.

use crate::batch::TimeBase;
use crate::filter::{Clean, GlitchFilter};
use crate::level::Levels;
use crate::pace::{PULSES_MIN, usual};
use alloc::vec::Vec;
use ww_si::Nanos;

/// The filter by itself is this part of the usual half period or bit.
const PART: i64 = 8;
/// How many pulses of the clock are looked at together.
const PULSES_MAX: usize = 64;
/// Most changes looked at together, on all lines.
const BLOCK_MAX: usize = 16_384;
/// Without a chip select, a pause this many times longer than every pulse before it ends a look: the clock may be another
/// one after it.
const PAUSE: i64 = 16;

/// What the shortest pulse of a line is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    /// An eighth of the usual half period of the clock, or of a bit.
    #[default]
    Auto,
    /// Every pulse counts.
    Off,
    /// This long.
    Set(Nanos<u64>),
}

/// What tells how fast the lines are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaceOf {
    /// The pulses of a clock.
    Clock {
        /// The clock's line.
        line: u8,
        /// The line that selects a chip, where there is one: the clock may be another one each time.
        select: Option<u8>,
    },
    /// Bits of this length.
    Bit(Nanos<u64>),
}

/// How the lines of a decoder are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setup {
    /// The filter of each line, in the order of the decoder's lines.
    pub filters: Vec<Filter>,
    /// What tells how fast they are.
    pub pace: PaceOf,
}

/// Where a block may end: before an edge of the select.
#[derive(Debug, Clone, Copy)]
struct Cut {
    /// When that edge is.
    at: i64,
    /// The changes before it.
    changes: usize,
    /// The pulses of the clock before it.
    pulses: usize,
}

/// The stage: raw changes in, clean ones out.
#[derive(Debug, Clone)]
pub struct Stage {
    setup: Setup,
    base: TimeBase,
    filter: GlitchFilter,
    /// The usual half period or bit, once known.
    usual: Option<i64>,
    /// The shortest pulse of each line.
    shortest: Vec<i64>,
    /// Changes not filtered yet, while the clock's pulses are looked at.
    block: Vec<(i64, Levels)>,
    pulses: Vec<i64>,
    cut: Option<Cut>,
    longest: i64,
    /// When the clock changed last within the block.
    edge: Option<i64>,
    last: Levels,
}

impl Stage {
    /// A stage for lines whose ticks are at `base`.
    #[must_use]
    pub fn new(setup: Setup, base: TimeBase) -> Self {
        let lines = setup.filters.len();
        let usual = match setup.pace {
            PaceOf::Bit(bit) => Some(base.ticks(bit)),
            PaceOf::Clock { .. } => None,
        };
        let mut stage = Self {
            setup,
            base,
            filter: GlitchFilter::new(lines),
            usual,
            shortest: alloc::vec![0; lines],
            block: Vec::new(),
            pulses: Vec::new(),
            cut: None,
            longest: 0,
            edge: None,
            last: Levels::default(),
        };
        stage.set_filters();
        stage
    }

    /// The usual half period of the clock or length of a bit, in ticks; `None` while it is not known.
    #[must_use]
    pub fn usual(&self) -> Option<i64> {
        self.usual
    }

    /// The shortest pulse of `line` that counts now, in ticks.
    #[must_use]
    pub fn shortest(&self, line: u8) -> i64 {
        self.shortest.get(usize::from(line)).copied().unwrap_or(0)
    }

    /// The levels are `levels` at `at`, whatever they were.
    pub fn state(&mut self, at: i64, levels: Levels, out: &mut Vec<Clean>) {
        self.pass(out);
        self.last = levels;
        self.filter.state(at, levels, out);
    }

    /// The levels are `levels` from `at` on, which is after every change before.
    pub fn change(&mut self, at: i64, levels: Levels, out: &mut Vec<Clean>) {
        let differs = core::mem::replace(&mut self.last, levels).differs(levels);
        let PaceOf::Clock { line, select } = self.setup.pace else {
            self.filter.change(at, levels, out);
            return;
        };
        let changed = |line: u8| (differs >> line) & 1 == 1;
        if select.is_some_and(changed) {
            self.select_edge(at, out);
        }
        if changed(line) {
            let pulse = self.edge.replace(at).map(|edge| at.saturating_sub(edge));
            if let Some(pulse) = pulse {
                let is_pause = select.is_none() && self.pulses.len() >= PULSES_MIN && pulse > self.longest.saturating_mul(PAUSE);
                if is_pause || self.pulses.len() >= PULSES_MAX {
                    self.pass(out);
                    self.edge = Some(at);
                }
                if !is_pause {
                    self.pulses.push(pulse);
                    self.longest = self.longest.max(pulse);
                }
            }
        }
        self.block.push((at, levels));
        if self.block.len() >= BLOCK_MAX {
            self.pass(out);
        }
    }

    /// The select changed at `at`. A block ends there, once the next edge of it shows that this is no short pulse: noise on
    /// the select would leave too few pulses in each block to tell the clock by.
    fn select_edge(&mut self, at: i64, out: &mut Vec<Clean>) {
        let shortest = self.usual.map_or(0, |usual| usual / PART);
        if let Some(cut) = self.cut.take() {
            if at.saturating_sub(cut.at) < shortest {
                return;
            }
            self.pass_until(cut, out);
        }
        // before the first clock nothing tells a short pulse of the select from a long one: what follows does
        if self.usual.is_some() || self.pulses.len() >= PULSES_MIN {
            self.cut = Some(Cut { at, changes: self.block.len(), pulses: self.pulses.len() });
        }
    }

    /// Nothing is known from tick `span.0` to `span.1`.
    pub fn gap(&mut self, span: (i64, i64), out: &mut Vec<Clean>) {
        self.pass(out);
        self.filter.gap(span, out);
    }

    /// Nothing changed up to `to`.
    pub fn hold(&mut self, to: i64, out: &mut Vec<Clean>) {
        self.pass(out);
        self.filter.hold(to, out);
    }

    /// Nothing more comes.
    pub fn finish(&mut self, out: &mut Vec<Clean>) {
        self.pass(out);
        self.filter.settle_all(out);
    }

    /// Ends the look at the clock and filters what waited for it.
    fn pass(&mut self, out: &mut Vec<Clean>) {
        if let Some(cut) = self.cut.take() {
            self.pass_until(cut, out);
        }
        let all = Cut { at: 0, changes: self.block.len(), pulses: self.pulses.len() };
        self.pass_until(all, out);
        (self.edge, self.longest) = (None, 0);
    }

    /// Finds the clock of the block before `cut` and filters that part.
    fn pass_until(&mut self, cut: Cut, out: &mut Vec<Clean>) {
        let mut pulses: Vec<i64> = self.pulses.drain(..cut.pulses).collect();
        if let Some(found) = usual(&mut pulses) {
            self.usual = Some(found);
            self.set_filters();
        }
        for (at, levels) in self.block.drain(..cut.changes) {
            self.filter.change(at, levels, out);
        }
    }

    fn set_filters(&mut self) {
        let own = self.usual.map_or(0, |usual| usual / PART);
        for (line, filter) in self.setup.filters.iter().enumerate() {
            let shortest = match filter {
                Filter::Auto => own,
                Filter::Off => 0,
                Filter::Set(time) => self.base.ticks(*time),
            };
            self.filter.set_shortest(line, shortest);
            if let Some(kept) = self.shortest.get_mut(line) {
                *kept = shortest;
            }
        }
    }
}
