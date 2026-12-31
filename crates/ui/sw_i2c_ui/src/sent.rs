//! What "Last" shows of the lane: a line per transaction, and one line for the reads of a timer (I2C-4).
//!
//! The lane does not say that a timer sent a read. So reads of a register the bus's file has a timer for are taken as
//! the timer's when they follow each other about as far apart as it reads. A read a person makes in between stays a
//! line of its own.

use crate::lane::Moved;
use sw_api::sw_api_types::{SessionTime, TrackRef};
use sw_api::sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use ww_i2c::I2cAddress;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// Most lines kept; older ones stay on the timeline alone.
pub(crate) const LINES_MAX: usize = 500;
/// Two reads of a timer are at most this many of its periods apart: one or two may have been left out.
const PERIODS_MAX: i64 = 3;

/// A register the bus's file has a timer for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timer {
    /// The 7-bit address of its chip.
    pub(crate) address: u8,
    /// The bytes that name the register on the bus.
    pub(crate) pointer: Vec<u8>,
    pub(crate) every: Millis<u32>,
}

impl Timer {
    /// Whether `call` is a read of its register.
    fn reads(&self, call: &I2cCallOwned) -> bool {
        let is_its_register = matches!(
            call.parts.as_slice(),
            [I2cPartOwned::Write { data }, I2cPartOwned::Read { .. }] if data.as_slice() == self.pointer
        );
        is_its_register && I2cAddress::seven(self.address) == Some(call.addr)
    }

    /// Whether a read at `at` can be its next one after that at `before`.
    fn follows(&self, before: SessionTime, at: SessionTime) -> bool {
        let every: Option<Nanos<i64>> = self.every.convert();
        let apart = at.raw().saturating_sub(before.raw());
        every.is_some_and(|every| apart >= every.get() / 2 && apart <= every.get().saturating_mul(PERIODS_MAX))
    }
}

/// The reads of a timer that share a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Run {
    pub(crate) every: Millis<u32>,
    pub(crate) reads: Count<Item, u64>,
    /// How many of them the chip did not answer.
    pub(crate) missed: Count<Item, u64>,
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SentLine {
    /// The transaction; the last one of a timer.
    pub(crate) last: Moved,
    /// The timer whose reads share the line; `None` for a transaction of its own.
    pub(crate) run: Option<Run>,
}

fn missed(moved: &Moved) -> Count<Item, u64> {
    Count::new(u64::from(moved.call.outcome != I2cOutcomeOwned::Done))
}

/// The lines, by rising time of their last transaction.
#[derive(Debug, Default)]
pub(crate) struct SentLines {
    lines: Vec<SentLine>,
    /// Older transactions were left out.
    is_cut: bool,
}

impl SentLines {
    /// The lines, the oldest first.
    pub(crate) fn lines(&self) -> &[SentLine] {
        &self.lines
    }

    /// Whether older transactions stand on the timeline alone.
    pub(crate) const fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Notes that a look at the lane left older transactions out.
    pub(crate) const fn cut(&mut self) {
        self.is_cut = true;
    }

    /// Takes `moved`, by rising time, with the reads of `timers` in a line each.
    pub(crate) fn take(&mut self, moved: Vec<Moved>, timers: &[Timer]) {
        for moved in moved {
            self.add(moved, timers);
        }
        let over = self.lines.len().saturating_sub(LINES_MAX);
        self.lines.drain(..over);
        self.is_cut |= over > 0;
    }

    /// Puts the reads of `timers` that have a line each into one, once the timers changed.
    pub(crate) fn regroup(&mut self, timers: &[Timer]) {
        for line in std::mem::take(&mut self.lines) {
            if line.run.is_some() {
                self.lines.push(line);
            } else {
                self.add(line.last, timers);
            }
        }
    }

    /// Drops the lines of tracks that are gone.
    pub(crate) fn keep_tracks(&mut self, is_there: impl Fn(TrackRef) -> bool) {
        self.lines.retain(|line| is_there(line.last.track));
    }

    fn add(&mut self, moved: Moved, timers: &[Timer]) {
        let timer = timers.iter().find(|timer| timer.reads(&moved.call));
        let before = timer.and_then(|timer| {
            let is_before = |line: &SentLine| timer.reads(&line.last.call) && timer.follows(line.last.at, moved.at);
            // a read a person made just before is no part of a timer that already has a line
            let of_a_run = self.lines.iter().rposition(|line| line.run.is_some() && is_before(line));
            Some((timer, of_a_run.or_else(|| self.lines.iter().rposition(is_before))?))
        });
        let run = before.map(|(timer, at)| {
            let line = self.lines.remove(at);
            let (reads, not_answered) = line.run.map_or_else(|| (Count::new(1), missed(&line.last)), |run| (run.reads, run.missed));
            Run {
                every: timer.every,
                reads: reads.saturating_add(Count::new(1)),
                missed: not_answered.saturating_add(missed(&moved)),
            }
        });
        self.lines.push(SentLine { last: moved, run });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{RunId, TrackId};
    use sw_i2c::sent::call_of_line;
    use sw_item_text::ItemText as _;

    /// A timer that reads register 0x02 of the chip at 0x40 every 100 ms.
    fn timer() -> Timer {
        Timer { address: 0x40, pointer: vec![0x02], every: Millis::new(100) }
    }

    /// What `line` tells, sent `at`.
    fn moved(at: Millis<i64>, line: &str) -> Moved {
        let at: Nanos<i64> = at.convert().expect("a short time");
        Moved {
            track: TrackRef { run: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) },
            at: SessionTime::new(at),
            call: call_of_line(line, at, at).expect("a call"),
        }
    }

    fn told(lines: &SentLines) -> Vec<(String, Option<(u64, u64)>)> {
        let told = |line: &SentLine| (line.last.call.line(), line.run.map(|run| (run.reads.get(), run.missed.get())));
        lines.lines().iter().map(told).collect()
    }

    const READ: &str = "0x40 W 02 R 0C E4";
    const MISSED: &str = "0x40 W 02 R ×2: NACK on the address";
    const OTHER: &str = "0x68 W 75 R 71";

    #[test]
    fn the_reads_of_a_timer_share_a_line_and_others_keep_theirs() {
        let mut lines = SentLines::default();
        let at = Millis::new;
        let sent = vec![
            moved(at(0), READ),
            moved(at(100), MISSED),
            moved(at(130), OTHER),
            moved(at(200), READ),
        ];
        lines.take(sent, &[timer()]);
        assert_eq!(told(&lines), [(OTHER.to_owned(), None), (READ.to_owned(), Some((3, 1)))]);
        // a read a person makes comes too early to be the timer's
        lines.take(vec![moved(at(220), READ), moved(at(300), READ)], &[timer()]);
        assert_eq!(told(&lines), [(OTHER.to_owned(), None), (READ.to_owned(), None), (READ.to_owned(), Some((4, 1)))]);
    }

    #[test]
    fn a_timer_started_later_has_a_line_of_its_own() {
        let mut lines = SentLines::default();
        let sent = [0, 100, 5_000, 5_100].map(|at| moved(Millis::new(at), READ));
        lines.take(sent.to_vec(), &[timer()]);
        assert_eq!(told(&lines), [(READ.to_owned(), Some((2, 0))), (READ.to_owned(), Some((2, 0)))]);
    }

    #[test]
    fn a_register_without_a_timer_is_grouped_once_it_has_one() {
        let mut lines = SentLines::default();
        lines.take([0, 100, 200].map(|at| moved(Millis::new(at), READ)).to_vec(), &[]);
        assert_eq!(lines.lines().len(), 3);
        lines.regroup(&[timer()]);
        assert_eq!(told(&lines), [(READ.to_owned(), Some((3, 0)))]);
    }

    #[test]
    fn the_oldest_lines_go_first_and_it_is_said() {
        let mut lines = SentLines::default();
        let sent = (0..=LINES_MAX).map(|_line| moved(Millis::new(0), OTHER)).collect();
        lines.take(sent, &[]);
        assert_eq!((lines.lines().len(), lines.is_cut()), (LINES_MAX, true));
        lines.keep_tracks(|_gone| false);
        assert_eq!(lines.lines(), []);
    }
}
