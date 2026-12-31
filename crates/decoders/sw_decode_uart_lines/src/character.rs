//! A character in the making: which of its bits comes next, and the item it is written as.

use crate::items::CHARACTERS;
use crate::params::{Parity, StopBits, UartParams};
use sw_decode_api::{Output, Span};
use sw_lines::TimeBase;
use ww_api::prelude::*;
use ww_uart::{RxChunk, RxFlags};

/// Longest item in bytes: a chunk of one byte, with its flags and no time.
const ITEM_MAX: usize = 32;

/// What a bit of a character is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Start,
    /// A data bit, by its place in the byte.
    Data(u8),
    Parity,
    Stop,
}

/// The bits of every character of a line.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame {
    data: u8,
    /// Whether the ones are odd in number; `None` without a parity bit.
    is_odd: Option<bool>,
    stops: u8,
}

impl Frame {
    pub(crate) fn new(params: &UartParams) -> Self {
        let is_odd = match params.parity {
            Parity::Even => Some(false),
            Parity::Odd => Some(true),
            // one of a later version is refused by [UartParams::read]
            Parity::None | Parity::Unknown(_) => None,
        };
        Self {
            data: params.bits.get(),
            is_odd,
            stops: if params.stop == StopBits::Two { 2 } else { 1 },
        }
    }

    /// Its bits, from the start bit to the last stop bit.
    pub(crate) fn bits(&self) -> u8 {
        1 + self.data + u8::from(self.is_odd.is_some()) + self.stops
    }

    fn part(&self, nth: u8) -> Part {
        match nth.checked_sub(1) {
            None => Part::Start,
            Some(place) if place < self.data => Part::Data(place),
            Some(place) if place == self.data && self.is_odd.is_some() => Part::Parity,
            Some(_) => Part::Stop,
        }
    }
}

/// A character in the making, or read and not written yet.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Character {
    /// The falling edge of its start bit, as a tick.
    pub(crate) start: i64,
    /// The bits read so far; all of the frame once it is read.
    pub(crate) read: u8,
    byte: u8,
    /// Whether the ones so far are odd in number, the parity bit among them.
    is_odd: bool,
    /// Every bit so far was low.
    is_low: bool,
    is_parity_wrong: bool,
    is_stop_wrong: bool,
    /// A level was not known where a bit was read.
    pub(crate) is_unknown: bool,
}

impl Character {
    pub(crate) fn new(start: i64) -> Self {
        Self {
            start,
            read: 0,
            byte: 0,
            is_odd: false,
            is_low: true,
            is_parity_wrong: false,
            is_stop_wrong: false,
            is_unknown: false,
        }
    }

    /// Takes the next bit, at `level`. `false` when it was no start bit, so there is no character.
    pub(crate) fn take(&mut self, level: Option<bool>, frame: &Frame) -> bool {
        let part = frame.part(self.read);
        self.read = self.read.saturating_add(1);
        let Some(is_high) = level else {
            self.is_unknown = true;
            return true;
        };
        self.is_low &= !is_high;
        match part {
            Part::Start => return !is_high,
            Part::Data(place) => {
                self.byte |= u8::from(is_high) << place;
                self.is_odd ^= is_high;
            }
            Part::Parity => {
                self.is_odd ^= is_high;
                self.is_parity_wrong = frame.is_odd.is_some_and(|is_odd| is_odd != self.is_odd);
            }
            Part::Stop if !is_high => {
                self.is_stop_wrong = true;
                // a second stop bit tells nothing more
                self.read = frame.bits();
            }
            Part::Stop => {}
        }
        true
    }

    /// Writes it, ended at tick `end`.
    pub(crate) fn write(&self, end: i64, base: &TimeBase, out: &mut dyn Output) {
        // a stop bit was low among them, so this is no byte that anybody sent
        let is_break = self.is_low;
        let has_error = is_break || self.is_parity_wrong || self.is_stop_wrong;
        let flags = has_error.then_some(RxFlags {
            parity_error: self.is_parity_wrong && !is_break,
            framing_error: self.is_stop_wrong && !is_break,
            overrun: false,
            break_detected: is_break,
        });
        let byte = [self.byte];
        let chunk = RxChunk {
            // a time of a device's clock, which a line that was decoded has not
            end: None,
            flags,
            bytes: MaxLen::new_unchecked(RefVec::Slice { slice: &byte }),
        };
        let mut buffer = [0; ITEM_MAX];
        let item = chunk.to_ww_bytes(&mut buffer).expect("the buffer holds a chunk of one byte");
        let span = Span { start: base.at(self.start), end: base.at(end.max(self.start)) };
        out.put(&CHARACTERS.name, span, item);
    }
}
