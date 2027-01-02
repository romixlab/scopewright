//! What a capture of logic lines was set to and where it triggered (LA-1): items of a track beside its samples.
//!
//! The samples themselves are numbers of a series track and no items. Nothing here says how levels are stored, and nothing
//! names a type of the device's interface, which may change while a stored item may not.

use ww_api::prelude::*;
use ww_si::units::{Channel, Sample};
use ww_si::{Count, Hertz, Index, Nanos, Volt};

/// The type's path in [ITEMS_CRATE](crate::ITEMS_CRATE): `sw_items::LogicMark`.
pub const LOGIC_MARK_PATH: &str = "LogicMark";
/// The label of the track of marks; it has the dimensions [DEVICE_DIMENSION](crate::i2c::DEVICE_DIMENSION) and
/// [ANALYZER_DIMENSION].
pub const LOGIC_MARK_LABEL: &str = "Capture";
/// The dimension that tells the analyzer on the device: its path, `logic`.
pub const ANALYZER_DIMENSION: &str = "analyzer";
/// The condition by which a reader of a file says the samples a second of its digital channels, in hertz.
pub const LOGIC_RATE_CONDITION: &str = "sample rate";
/// The condition by which a reader of a file says how long its digital channels were sampled, in seconds, without the pauses.
pub const LOGIC_LENGTH_CONDITION: &str = "length";

/// Most lines of one capture.
pub const LOGIC_LINES_MAX: usize = 32;
/// Longest name of a line, in bytes.
pub const LOGIC_NAME_MAX: usize = 32;
/// Longest text of a trigger, in bytes.
pub const LOGIC_TRIGGER_MAX: usize = 512;
/// Longest reason for a capture that is not whole, in bytes.
pub const LOGIC_WHY_MAX: usize = 128;

/// A mark of a capture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct LogicMark<'i> {
    /// Where it begins, from the session's zero.
    pub start: Nanos<i64>,
    /// Where it ends, from the session's zero; never before `start`.
    pub end: Nanos<i64>,
    /// What it marks.
    pub what: LogicWhat<'i>,
}

/// What a mark says.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum LogicWhat<'i> {
    /// The capture, over the time its samples cover.
    Taken(LogicTake<'i>),
    /// The sample it triggered on.
    Triggered,
}

/// What a capture was set to, and what the device made of it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct LogicTake<'i> {
    /// How it was taken.
    pub way: LogicWay<'i>,
    /// Its lines, in the order of the track's channels.
    pub lines: MaxLen<RefVec<'i, LogicLine<'i>>, LOGIC_LINES_MAX>,
    /// The rate asked for.
    pub rate_asked: Hertz,
    /// The rate the device set, which the times of the samples follow.
    pub rate: Hertz,
    /// The input threshold asked for; `None` for the device's own.
    pub threshold: Option<Volt>,
    /// The samples written; those lost are not counted.
    pub samples: Count<Sample, u64>,
    /// Why it is not all that was asked for; `None` when it is.
    pub ended: Option<MaxLen<&'i str, LOGIC_WHY_MAX>>,
}

/// One line of a capture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct LogicLine<'i> {
    /// Its number on the device.
    pub channel: Index<Channel, u8>,
    /// Its name.
    pub name: MaxLen<&'i str, LOGIC_NAME_MAX>,
}

/// How a capture was taken.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum LogicWay<'i> {
    /// Into the device's memory, then read out.
    Capture {
        /// The samples asked for, those before the trigger included.
        samples: Count<Sample, u32>,
        /// The samples asked for before the trigger.
        pre_trigger: Count<Sample, u32>,
        /// What it waited for, in words: `now`, `D0 rises`.
        trigger: MaxLen<&'i str, LOGIC_TRIGGER_MAX>,
    },
    /// As a stream, until it was stopped.
    Stream,
}
