//! The line read as characters: where one starts, and what each of its bits is.

use crate::UART_LINES;
use crate::character::{Character, Frame};
use crate::params::UartParams;
use sw_decode_api::{Output, Span};
use sw_items::lines::{LineNote, LineNoteWhat};
use sw_lines::{Clean, Levels, LinesDecoder, NOTES, Reading, Recent, TimeBase};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Item;

/// The line, by its place in [UART_LINES].
const RX: u8 = 0;
/// A bit is cut into so many parts.
const PARTS: u32 = 16;
/// The points around the middle of a bit that decide it together, in those parts.
const POINTS: [u32; 7] = [5, 6, 7, 8, 9, 10, 11];
/// The last of them: a bit is read once the line is known up to it.
const LAST_POINT: u32 = 11;
/// More than half of the points.
const MAJORITY: usize = POINTS.len() / 2 + 1;
/// The nanoseconds of a second.
const SECOND: u128 = 1_000_000_000;
/// Longest note in bytes.
const NOTE_MAX: usize = 128;

/// Where the line is. A level is `true` where the line rests, whichever level that is on the wire.
#[derive(Debug)]
pub(crate) struct Wire {
    params: UartParams,
    frame: Frame,
    line: Recent,
    level: Option<bool>,
    /// When the line fell, while it is low since.
    fell: Option<i64>,
    open: Option<Character>,
    /// The first tick told.
    first: Option<i64>,
    /// The last tick told.
    last: i64,
    /// Characters left out, as a level inside them is not known.
    not_read: Count<Item, u64>,
}

impl Wire {
    pub(crate) fn new(params: UartParams) -> Self {
        Self {
            params,
            frame: Frame::new(&params),
            line: Recent::default(),
            level: None,
            fell: None,
            open: None,
            first: None,
            last: 0,
            not_read: Count::new(0),
        }
    }

    fn level_in(&self, levels: Levels) -> Option<bool> {
        levels.of(RX).map(|is_high| is_high != self.params.inverted)
    }

    /// The tick so many sixteenths of a bit after `start`: from the start each time, so nothing adds up.
    fn tick(&self, base: &TimeBase, start: i64, parts: u32) -> i64 {
        let per = u128::from(base.num.max(1)) * u128::from(self.params.baud.get()) * u128::from(PARTS);
        let after = u128::from(parts) * SECOND * u128::from(base.den.max(1)) / per;
        start.saturating_add(i64::try_from(after).unwrap_or(i64::MAX))
    }

    /// The tick `point` parts into bit `nth` of the character that starts at `start`.
    fn point(&self, base: &TimeBase, (start, nth): (i64, u8), point: u32) -> i64 {
        self.tick(base, start, u32::from(nth) * PARTS + point)
    }

    /// The level of bit `nth`: that of most of its points, `None` when most of them have no known one alike.
    fn bit(&self, base: &TimeBase, of: (i64, u8)) -> Option<bool> {
        let levels = POINTS.map(|point| self.line.before(self.point(base, of, point)));
        let most = |wanted: bool| levels.iter().filter(|level| **level == Some(wanted)).count() >= MAJORITY;
        if most(true) {
            Some(true)
        } else if most(false) {
            Some(false)
        } else {
            None
        }
    }

    /// Reads every bit that is decided by what is known up to `now`.
    fn advance(&mut self, base: &TimeBase, now: i64, out: &mut dyn Output) {
        // each round reads a bit, ends a character, or starts one at a later edge
        while let Some(open) = self.open {
            let is_read = open.read >= self.frame.bits();
            let point = if is_read { 0 } else { LAST_POINT };
            let due = self.point(base, (open.start, open.read), point);
            if due > now {
                return;
            }
            if is_read {
                self.end(base, due, out);
            } else {
                self.read_bit(base, open, out);
            }
        }
    }

    fn read_bit(&mut self, base: &TimeBase, mut open: Character, out: &mut dyn Output) {
        let nth = open.read;
        let level = self.bit(base, (open.start, nth));
        if !open.take(level, &self.frame) {
            // no start bit; one may have begun since
            let later = self.fell.filter(|fell| *fell > open.start);
            self.open = later.map(Character::new);
            return;
        }
        self.open = Some(open);
        if open.read < self.frame.bits() || level == Some(false) {
            return;
        }
        // a fast sender may begin the next one before the last point of the stop bit
        let begin = self.point(base, (open.start, nth), 0);
        if let Some(fell) = self.fell.filter(|fell| *fell > begin) {
            self.end(base, fell, out);
            self.open = Some(Character::new(fell));
        }
    }

    /// Ends the open character at `end`: it is written, or counted when it is not whole or not known.
    fn end(&mut self, base: &TimeBase, end: i64, out: &mut dyn Output) {
        let Some(open) = self.open.take() else { return };
        if open.is_unknown || open.read < self.frame.bits() {
            self.not_read = self.not_read.saturating_add(Count::new(1));
        } else {
            open.write(end, base, out);
        }
    }

    /// Nothing is known from `from` on.
    fn lose(&mut self, base: &TimeBase, from: i64, out: &mut dyn Output) {
        self.advance(base, from, out);
        self.end(base, from, out);
        (self.level, self.fell) = (None, None);
        self.line.restart(from, None);
    }

    fn change(&mut self, base: &TimeBase, (at, level): (i64, Option<bool>), out: &mut dyn Output) {
        self.advance(base, at, out);
        self.line.change(at, level);
        let was = core::mem::replace(&mut self.level, level);
        if was == level {
            return;
        }
        // an edge out of an unknown level is no start: nobody knows when it was
        self.fell = (was == Some(true) && level == Some(false)).then_some(at);
        let is_free = self.open.is_none_or(|open| open.read >= self.frame.bits());
        if self.fell.is_some() && is_free {
            // the stop bit of the one before ends here at the latest
            self.end(base, at, out);
            self.open = Some(Character::new(at));
        }
    }

    /// Says how many characters were left out. The note begins where the lines do, as every note does.
    fn tell_not_read(&self, base: &TimeBase, out: &mut dyn Output) {
        if self.not_read.get() == 0 {
            return;
        }
        let first = self.first.unwrap_or(self.last);
        let (start, end) = (base.at(first), base.at(self.last.max(first)));
        let what = LineNoteWhat::NotRead {
            line: MaxLen::new_unchecked(UART_LINES[usize::from(RX)].name),
            words: self.not_read,
        };
        let mut buffer = [0; NOTE_MAX];
        let note = LineNote { start, end, what };
        let bytes = note.to_ww_bytes(&mut buffer).expect("the buffer holds the longest note");
        out.put(&NOTES.name, Span { start, end }, bytes);
    }
}

impl LinesDecoder for Wire {
    fn step(&mut self, reading: &Reading, step: Clean, out: &mut dyn Output) {
        let base = &reading.base;
        let (from, to) = match step {
            // the filter tells of these; an item has no place for a mark
            Clean::TakenOut { .. } => return,
            Clean::Level { at, .. } | Clean::Change { at, .. } => (at, at),
            Clean::Gap { from, to } => (from, to),
            Clean::Held { to } => (to, to),
        };
        self.first.get_or_insert(from);
        match step {
            Clean::Level { at, levels } => {
                self.lose(base, at, out);
                self.level = self.level_in(levels);
                self.line.restart(at, self.level);
            }
            Clean::Change { at, levels } => self.change(base, (at, self.level_in(levels)), out),
            Clean::Gap { from, .. } => self.lose(base, from, out),
            Clean::Held { to } => self.advance(base, to, out),
            Clean::TakenOut { .. } => {}
        }
        self.last = to;
    }

    fn finish(&mut self, reading: &Reading, out: &mut dyn Output) {
        self.lose(&reading.base, self.last, out);
        self.tell_not_read(&reading.base, out);
    }
}
