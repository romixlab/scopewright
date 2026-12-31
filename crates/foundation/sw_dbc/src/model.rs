//! What a DBC file says of a bus: its messages and their signals.

use crate::{Layout, Problem, Unmarked};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::RangeInclusive;
use sw_can_items::RawNumber;
use ww_can_bus::CanId;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};

/// Most messages of a file.
pub const MESSAGES_MAX: usize = 20_000;
/// Most named values of a signal.
pub const LABELS_MAX: usize = 4_096;
/// Most ranges of a selector's values that pick one signal.
pub const RANGES_MAX: usize = 1_024;
/// Most selectors one above the other: a file that nests deeper, or in a circle, picks nothing there.
const SELECTORS_MAX: usize = 8;

/// A DBC file, as far as it could be read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Database {
    /// Its messages by the identifiers of their frames.
    pub messages: BTreeMap<CanId, Message>,
    /// What could not be read, in the order of the lines: the first [PROBLEMS_MAX](crate::PROBLEMS_MAX).
    pub problems: Vec<Problem>,
    /// How many problems more there are.
    pub more_problems: Count<Item, u32>,
    /// The messages whose identifiers are read as 29 bits long though the file does not mark them so; `None` for none.
    pub unmarked: Option<Unmarked>,
}

impl Database {
    /// The signal of the lane `lane`, as [lane_name] writes it, with its message; `None` when there is none.
    pub fn find(&self, lane: &str) -> Option<(CanId, &Message, &Signal)> {
        let (message_name, signal_name) = lane.split_once('.')?;
        self.messages
            .iter()
            .filter(|(_, message)| message.name == message_name)
            .find_map(|(id, message)| Some((*id, message, message.signals.iter().find(|signal| signal.name == signal_name)?)))
    }
}

/// The name of the lane of `signal` of `message`: `Engine.Speed`.
pub fn lane_name(message: &Message, signal: &Signal) -> String {
    format!("{}.{}", message.name, signal.name)
}

/// A message: the frames of one identifier.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Its name: `EngineData`.
    pub name: String,
    /// The length of its data.
    pub length: Bytes<u8>,
    /// The node that sends it; empty when the file names none.
    pub sender: String,
    /// Its signals, in the file's order.
    pub signals: Vec<Signal>,
    /// The time from one frame to the next, where the file tells one: its `GenMsgCycleTime`. A file's 0 is none.
    pub cycle: Option<Millis<u32>>,
    /// What the file says about it, over several lines or on one; empty for nothing.
    pub comment: String,
}

impl Message {
    /// The signals a frame with `data` carries, in the file's order: every plain one, and of the multiplexed ones those
    /// whose selector has a value that picks them. One past the end of `data` is among them, as a signal that is missing.
    pub fn picked<'a>(&'a self, data: &'a [u8]) -> impl Iterator<Item = &'a Signal> {
        self.signals.iter().filter(move |signal| self.is_picked(signal, data, SELECTORS_MAX))
    }

    /// Whether `data` carries `signal`, with at most `depth` selectors above it.
    fn is_picked(&self, signal: &Signal, data: &[u8], depth: usize) -> bool {
        let Some(selection) = &signal.multiplex.by else { return true };
        let Some(depth) = depth.checked_sub(1) else { return false };
        let is_selector = |other: &&Signal| match &selection.selector {
            Some(name) => other.name == *name,
            None => other.multiplex.is_selector && other.multiplex.by.is_none(),
        };
        let Some(selector) = self.signals.iter().find(is_selector) else {
            return false;
        };
        let picks = selector
            .layout
            .read(data)
            .is_some_and(|value| selection.values.iter().any(|range| range.contains(&value)));
        picks && self.is_picked(selector, data, depth)
    }
}

/// How a signal takes part in multiplexing: selectors pick which of the others a frame carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Multiplex {
    /// Whether its value picks others.
    pub is_selector: bool,
    /// What picks it; `None` for a signal that every frame carries.
    pub by: Option<Selection>,
}

/// When a frame carries a multiplexed signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The name of the selector; `None` for the message's one plain selector.
    pub selector: Option<String>,
    /// The values of the selector that pick the signal.
    pub values: Vec<RangeInclusive<u64>>,
}

/// What a signal's bits are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumberKind {
    /// An unsigned whole number.
    Unsigned,
    /// A signed whole number, in two's complement.
    Signed,
    /// An IEEE 754 number of 32 bits.
    Single,
    /// An IEEE 754 number of 64 bits.
    Double,
}

/// The limits a file gives the value of a signal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// The least value.
    pub min: f64,
    /// The greatest value.
    pub max: f64,
}

/// A signal: some bits of a message.
#[derive(Debug, Clone, PartialEq)]
pub struct Signal {
    /// Its name: `EngineSpeed`.
    pub name: String,
    /// Where its bits lie.
    pub layout: Layout,
    /// What its bits are.
    pub number: NumberKind,
    /// What the raw number is multiplied by.
    pub factor: f64,
    /// What is added after.
    pub offset: f64,
    /// The limits of its value; `None` where the file gives none.
    pub limits: Option<Limits>,
    /// The unit of its value, as the file writes it; empty for none.
    pub unit: String,
    /// Its part in multiplexing.
    pub multiplex: Multiplex,
    /// The names of raw numbers, in the file's order.
    pub labels: Vec<(i64, String)>,
    /// What the file says about it, over several lines or on one; empty for nothing.
    pub comment: String,
}

impl Signal {
    /// Its number in a frame with `data`; `None` when the frame ends before the signal does.
    pub fn raw(&self, data: &[u8]) -> Option<RawNumber> {
        let bits = self.layout.read(data)?;
        Some(match self.number {
            NumberKind::Unsigned => RawNumber::Unsigned(bits),
            NumberKind::Signed => {
                let unused = 64_u32.checked_sub(u32::from(self.layout.length.get()))?;
                RawNumber::Signed((bits.checked_shl(unused)?.cast_signed()).checked_shr(unused)?)
            }
            NumberKind::Single => RawNumber::Float(f64::from(f32::from_bits(u32::try_from(bits).ok()?))),
            NumberKind::Double => RawNumber::Float(f64::from_bits(bits)),
        })
    }

    /// The value of the raw number `raw`.
    pub fn value(&self, raw: RawNumber) -> f64 {
        #[expect(
            clippy::cast_precision_loss,
            reason = "a value is a double, as every reader of DBC files has it; the raw number is kept"
        )]
        let number = match raw {
            RawNumber::Unsigned(number) => number as f64,
            RawNumber::Signed(number) => number as f64,
            RawNumber::Float(number) => number,
            // of a newer app, and never made here
            RawNumber::Unknown(_) => f64::NAN,
        };
        number * self.factor + self.offset
    }

    /// The name of the raw number `raw`; `None` when the file gives it none.
    pub fn label(&self, raw: RawNumber) -> Option<&str> {
        let number = match raw {
            RawNumber::Unsigned(number) => i64::try_from(number).ok()?,
            RawNumber::Signed(number) => number,
            RawNumber::Float(_) | RawNumber::Unknown(_) => return None,
        };
        self.labels.iter().find(|(of, _)| *of == number).map(|(_, label)| label.as_str())
    }

    /// Whether `value` lies outside the limits.
    pub fn is_outside(&self, value: f64) -> bool {
        self.limits.is_some_and(|limits| !(limits.min..=limits.max).contains(&value))
    }
}
