//! The filter of short pulses. It works on changes, so a quiet line costs nothing.

use crate::level::Levels;
use alloc::collections::VecDeque;
use alloc::vec::Vec;

/// Most edges that wait for a pulse to be told short or long. Past them the pulse that waits longest counts as long.
const WAITING_MAX: usize = 65_536;

/// What comes out of the filter, in order of time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clean {
    /// The levels at a tick, stated and no change: at the begin, and after a gap.
    Level {
        /// The tick.
        at: i64,
        /// The levels.
        levels: Levels,
    },
    /// One line or several changed.
    Change {
        /// The tick.
        at: i64,
        /// The levels from then on.
        levels: Levels,
    },
    /// A pulse that began here was taken out.
    TakenOut {
        /// Where it began.
        at: i64,
        /// The line.
        line: u8,
    },
    /// Nothing is known from one tick to another.
    Gap {
        /// The first tick not known.
        from: i64,
        /// The first tick known again.
        to: i64,
    },
    /// The levels hold up to this tick.
    Held {
        /// The tick.
        to: i64,
    },
}

/// One line of the filter.
#[derive(Debug, Clone, Default)]
struct Line {
    /// The level before the edge that waits.
    level: Option<bool>,
    /// An edge that may be the begin of a short pulse: when, and to what.
    waits: Option<(i64, Option<bool>)>,
    /// The shortest pulse that counts, in ticks.
    shortest: i64,
}

/// What happened on a line, settled.
#[derive(Debug, Clone, Copy)]
enum Settled {
    Edge(Option<bool>),
    TakenOut,
}

/// Takes pulses out that are shorter than the shortest of their line: both edges go, the others keep their times.
#[derive(Debug, Clone, Default)]
pub(crate) struct GlitchFilter {
    lines: Vec<Line>,
    /// Settled, and not told yet as an edge before it still waits.
    settled: VecDeque<(i64, u8, Settled)>,
    /// The levels after the last change told.
    told: Levels,
    /// The levels after the last change taken in.
    taken: Levels,
}

impl GlitchFilter {
    /// For `lines` lines that count every pulse.
    pub(crate) fn new(lines: usize) -> Self {
        Self { lines: alloc::vec![Line::default(); lines], ..Self::default() }
    }

    /// Lets `line` count pulses of `shortest` ticks and more from now on.
    pub(crate) fn set_shortest(&mut self, line: usize, shortest: i64) {
        if let Some(line) = self.lines.get_mut(line) {
            line.shortest = shortest;
        }
    }

    /// The levels are `levels` at `at`, whatever they were.
    pub(crate) fn state(&mut self, at: i64, levels: Levels, out: &mut Vec<Clean>) {
        self.settle_all(out);
        for (nth, line) in (0_u8..).zip(&mut self.lines) {
            line.level = levels.of(nth);
        }
        (self.told, self.taken) = (levels, levels);
        out.push(Clean::Level { at, levels });
    }

    /// The levels are `levels` from `at` on.
    pub(crate) fn change(&mut self, at: i64, levels: Levels, out: &mut Vec<Clean>) {
        self.settle_until(at);
        let differs = self.taken.differs(levels);
        self.taken = levels;
        for nth in (0_u8..).take(self.lines.len()).filter(|nth| (differs >> nth) & 1 == 1) {
            self.edge(at, nth, levels.of(nth));
        }
        self.tell(at, out);
        if self.settled.len() > WAITING_MAX {
            self.settle_all(out);
        }
    }

    /// Nothing changed up to `to`.
    pub(crate) fn hold(&mut self, to: i64, out: &mut Vec<Clean>) {
        self.settle_until(to);
        self.tell(to, out);
        let waits = self.first_waiting();
        out.push(Clean::Held { to: waits.map_or(to, |waits| waits.min(to)) });
    }

    /// Nothing is known from `from` to `to`: how long a pulse open there was is not known, so it counts.
    pub(crate) fn gap(&mut self, (from, to): (i64, i64), out: &mut Vec<Clean>) {
        self.settle_all(out);
        out.push(Clean::Gap { from, to });
    }

    /// Settles every edge that waits.
    pub(crate) fn settle_all(&mut self, out: &mut Vec<Clean>) {
        self.settle_until(i64::MAX);
        self.tell(i64::MAX, out);
    }

    /// Line `nth` goes to `level` at `at`.
    fn edge(&mut self, at: i64, nth: u8, level: Option<bool>) {
        let Some(line) = self.lines.get_mut(usize::from(nth)) else { return };
        let begun = line.waits.take();
        if line.level != level {
            line.waits = Some((at, level));
        }
        if let Some((begun, _)) = begun {
            self.keep(begun, nth, Settled::TakenOut);
        }
        // a line that counts every pulse waits for nothing
        self.settle_line(nth, at);
    }

    /// Settles the edge of line `nth` once its pulse is long enough at `now`.
    fn settle_line(&mut self, nth: u8, now: i64) {
        let Some(line) = self.lines.get_mut(usize::from(nth)) else { return };
        let is_long = |(at, _): &mut (i64, Option<bool>)| now == i64::MAX || now.saturating_sub(*at) >= line.shortest;
        if let Some((at, level)) = line.waits.take_if(is_long) {
            line.level = level;
            self.keep(at, nth, Settled::Edge(level));
        }
    }

    fn settle_until(&mut self, now: i64) {
        for nth in (0_u8..).take(self.lines.len()) {
            self.settle_line(nth, now);
        }
    }

    /// Puts what `line` did at `at` to its place in time.
    fn keep(&mut self, at: i64, line: u8, what: Settled) {
        let place = self.settled.partition_point(|(other, ..)| *other <= at);
        self.settled.insert(place, (at, line, what));
    }

    fn first_waiting(&self) -> Option<i64> {
        self.lines.iter().filter_map(|line| line.waits.map(|(at, _)| at)).min()
    }

    /// Tells what is settled up to `now` and before every edge that waits; the edges of one tick as one change.
    fn tell(&mut self, now: i64, out: &mut Vec<Clean>) {
        let waits = self.first_waiting();
        let may_go = |at: i64| at <= now && waits.is_none_or(|waits| at < waits);
        while let Some((at, ..)) = self.settled.front().copied().filter(|(at, ..)| may_go(*at)) {
            let mut levels = self.told;
            while let Some((_, line, what)) = self.settled.pop_front_if(|(other, ..)| *other == at) {
                match what {
                    Settled::Edge(level) => levels = levels.with(line, level),
                    Settled::TakenOut => out.push(Clean::TakenOut { at, line }),
                }
            }
            if levels != self.told {
                self.told = levels;
                out.push(Clean::Change { at, levels });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The filter of two lines, the first with `shortest`, over `changes` of their bits, then held to 1 000.
    fn filtered(shortest: i64, changes: &[(i64, u64)]) -> Vec<Clean> {
        let mut filter = GlitchFilter::new(2);
        filter.set_shortest(0, shortest);
        let mut out = Vec::new();
        filter.state(0, Levels::default(), &mut out);
        for (at, value) in changes {
            filter.change(*at, Levels::new(*value, 0), &mut out);
        }
        filter.hold(1_000, &mut out);
        assert_eq!(out.remove(0), Clean::Level { at: 0, levels: Levels::default() });
        assert_eq!(out.pop(), Some(Clean::Held { to: 1_000 }));
        out
    }

    fn change(at: i64, value: u64) -> Clean {
        Clean::Change { at, levels: Levels::new(value, 0) }
    }

    #[test]
    fn a_short_pulse_goes_with_both_edges_and_is_told() {
        let clean = filtered(10, &[(100, 1), (200, 0), (205, 1), (300, 0)]);
        assert_eq!(clean, [change(100, 1), Clean::TakenOut { at: 200, line: 0 }, change(300, 0)]);
    }

    #[test]
    fn a_pulse_of_the_shortest_length_counts() {
        assert_eq!(filtered(10, &[(100, 1), (110, 0)]), [change(100, 1), change(110, 0)]);
    }

    #[test]
    fn ringing_leaves_the_edge_it_settles_on() {
        let clean = filtered(10, &[(100, 1), (103, 0), (106, 1), (109, 0), (112, 1)]);
        let taken = |at| Clean::TakenOut { at, line: 0 };
        assert_eq!(clean, [taken(100), taken(106), change(112, 1)]);
    }

    #[test]
    fn a_line_without_a_filter_keeps_its_order_with_one_that_waits() {
        let clean = filtered(10, &[(100, 1), (103, 3), (105, 1)]);
        assert_eq!(clean, [change(100, 1), change(103, 3), change(105, 1)]);
    }

    #[test]
    fn edges_of_one_tick_stay_one_change() {
        assert_eq!(filtered(10, &[(100, 3), (200, 0)]), [change(100, 3), change(200, 0)]);
    }

    #[test]
    fn a_pulse_open_at_a_gap_counts() {
        let mut filter = GlitchFilter::new(1);
        filter.set_shortest(0, 10);
        let mut out = Vec::new();
        filter.state(0, Levels::default(), &mut out);
        filter.change(100, Levels::new(1, 0), &mut out);
        filter.gap((102, 200), &mut out);
        assert_eq!(out.split_off(1), [change(100, 1), Clean::Gap { from: 102, to: 200 }]);
    }
}
