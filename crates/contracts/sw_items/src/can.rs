//! What a signal file makes of the frames of a CAN bus (CAN-6): a message with its signals per frame, and the value of
//! one signal, held until the next.
//!
//! A [CanMessage] is a span item over its frame. It keeps each signal's raw number beside the scaled one, so nothing
//! the bus carried is lost to rounding. A signal drawn as a lane of its own has one of three types: [SignalQuantity]
//! where the file's unit is a known one, [SignalNumber] where it is not, both drawn as curves, and [SignalState] where
//! the file names the values.

use ww_api::prelude::*;
use ww_can_bus::CanId;
#[cfg(feature = "std")]
use ww_si::AnyQuantityOwned;
use ww_si::{AnyQuantity, Bytes};

/// The path of a message's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const CAN_MESSAGE_PATH: &str = "can::CanMessage";
/// The path of the type of a signal with a known unit.
pub const SIGNAL_QUANTITY_PATH: &str = "can::SignalQuantity";
/// The path of the type of a signal without a known unit.
pub const SIGNAL_NUMBER_PATH: &str = "can::SignalNumber";
/// The path of the type of a signal with named values.
pub const SIGNAL_STATE_PATH: &str = "can::SignalState";

/// The label of a bus's track of frames that the app or a log makes; a device's own is called by its stream's path.
pub const CAN_LABEL: &str = "CAN";
/// The dimension of such a track that names its bus.
pub const CAN_BUS_DIMENSION: &str = "bus";
/// Longest name of a message or a signal, in bytes; longer ones are cut.
pub const CAN_NAME_MAX: usize = 128;
/// Longest unit of a signal, in bytes; longer ones are cut.
pub const CAN_UNIT_MAX: usize = 32;
/// Longest name of a value, in bytes; longer ones are cut.
pub const CAN_LABEL_MAX: usize = 128;
/// Most signals of one message: one for each bit of the longest CAN FD frame.
pub const CAN_SIGNALS_MAX: usize = 512;

/// A frame that a message of the file describes, decoded.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct CanMessage<'i> {
    /// The frame's identifier.
    pub id: CanId,
    /// The message's name in the file: `EngineData`.
    pub name: MaxLen<&'i str, CAN_NAME_MAX>,
    /// The signals the frame carries, in the file's order: of a multiplexed message, those its selector picks.
    pub signals: MaxLen<RefVec<'i, CanSignal<'i>>, CAN_SIGNALS_MAX>,
    /// Why signals are missing; `None` when the frame is as the file describes it.
    pub problem: Option<CanProblem>,
}

/// Why a [CanMessage] lacks signals the file gives it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CanProblem {
    /// The frame is shorter than the message: the signals past its end are left out.
    Short {
        /// The length the file gives.
        wanted: Bytes<u8>,
        /// The length of the frame.
        got: Bytes<u8>,
    },
    /// The signals together are longer than an item may be: all are left out.
    TooLong,
}

/// One signal of a [CanMessage].
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct CanSignal<'i> {
    /// Its name in the file: `EngineSpeed`.
    pub name: MaxLen<&'i str, CAN_NAME_MAX>,
    /// Its number as the bus carried it.
    pub raw: RawNumber,
    /// The number times the file's factor, plus its offset.
    pub value: f64,
    /// The unit of the value, as the file writes it; empty for none.
    pub unit: MaxLen<&'i str, CAN_UNIT_MAX>,
    /// The name the file gives the raw number: `Reverse`.
    pub label: Option<MaxLen<&'i str, CAN_LABEL_MAX>>,
    /// Whether the value lies outside the limits of the file.
    pub outside: bool,
}

/// The number of a signal as the bus carries it, before factor and offset.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum RawNumber {
    /// An unsigned whole number.
    Unsigned(u64),
    /// A signed whole number.
    Signed(i64),
    /// An IEEE 754 number of 32 or 64 bits.
    Float(f64),
}

/// The value of a signal whose unit is known, until the next.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct SignalQuantity<'i> {
    /// The scaled value with its unit.
    pub value: AnyQuantity<'i>,
}

/// The value of a signal without a known unit, until the next. The name of its lane says the unit's text.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct SignalNumber {
    /// The scaled value.
    pub value: f64,
}

/// The state a signal with named values is in, until the next.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct SignalState<'i> {
    /// Its number as the bus carried it.
    pub raw: RawNumber,
    /// The name of the state; `None` for a number the file does not name.
    pub label: Option<MaxLen<&'i str, CAN_LABEL_MAX>>,
}
