//! The signals of a simulation or a logic analyzer as items on tracks, a track for each signal that no bank holds (FILE-38).
//!
//! A signal of bits has [WaveLevels] as span items: the levels it has until it changes. All nine levels of VHDL's
//! `std_logic` are kept, the four of Verilog among them. A real number is an instant with a [WaveFineNumber] where the file
//! counts in steps finer than a nanosecond, else with the plain number of `sw_can_items`. A text is a [WaveText].
//!
//! A track counts nanoseconds. A file may count down to femtoseconds, so an item keeps what its time has beyond the
//! nanosecond it stands at ([WaveTime]): the time of the file is kept exactly.

use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Fixed, prefix, units};

/// The path of the type of a signal of bits in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const WAVE_LEVELS_PATH: &str = "wave::WaveLevels";
/// The path of the type of a real number in a file with steps finer than a nanosecond.
pub const WAVE_FINE_NUMBER_PATH: &str = "wave::WaveFineNumber";
/// The path of the type of a text or an event.
pub const WAVE_TEXT_PATH: &str = "wave::WaveText";
/// The path of the list of scopes that a reader gives of a file.
pub const WAVE_SCOPES_PATH: &str = "wave::WaveScopes";

/// Most bytes of a plane of [WaveLevels]: 4,096 bits.
pub const WAVE_PLANE_MAX: usize = 512;
/// Longest text of a [WaveText], in bytes.
pub const WAVE_TEXT_MAX: usize = 1024;
/// Most scopes of a [WaveScopes].
pub const WAVE_SCOPES_MAX: usize = 1024;
/// Longest path of a [WaveScope], in bytes.
pub const WAVE_PATH_MAX: usize = 1024;

/// How many bits a signal has.
pub type WaveWidth = Fixed<units::Bit, prefix::One, u32>;
/// A time below a nanosecond.
pub type WaveFemtos = Fixed<units::Second, prefix::Femto, u32>;

/// What the time of an item has beyond the nanosecond it stands at.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum WaveTime {
    /// Nothing: it is a whole nanosecond.
    Whole,
    /// It lies this much later, less than a nanosecond.
    After(WaveFemtos),
}

/// The levels of a signal, from the item's start until its end.
///
/// The level of a bit is made of four planes, in this order: `value`, `other`, `weak`, `special`. 0 is `0000`, 1 `1000`,
/// Z `0100`, X `1100`, L `0010`, H `1010`, W `1110`, U `1101` and `-` `1111`. Bit 0 of a signal is the lowest bit of the first
/// byte. A plane without a set bit is empty.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WaveLevels<'i> {
    /// How many bits it has, at least one.
    pub width: WaveWidth,
    /// The value of each bit.
    pub value: MaxLen<RefVec<'i, u8>, WAVE_PLANE_MAX>,
    /// Which bits are neither 0 nor 1.
    pub other: MaxLen<RefVec<'i, u8>, WAVE_PLANE_MAX>,
    /// Which bits are driven weakly.
    pub weak: MaxLen<RefVec<'i, u8>, WAVE_PLANE_MAX>,
    /// Which bits were never set, or do not matter.
    pub special: MaxLen<RefVec<'i, u8>, WAVE_PLANE_MAX>,
    /// What its start has beyond the nanosecond.
    pub time: WaveTime,
}

/// A real number, until the next.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct WaveFineNumber {
    /// The number.
    pub value: f64,
    /// What its time has beyond the nanosecond.
    pub time: WaveTime,
}

/// The text a signal has until it changes, or an event.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WaveText<'i> {
    /// The text; `None` for an event, which has only its time.
    pub text: Option<MaxLen<&'i str, WAVE_TEXT_MAX>>,
    /// What its start has beyond the nanosecond.
    pub time: WaveTime,
}

/// The scopes of a file, for a person to pick from. It is on no track: a reader gives it beside what it found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WaveScopes<'i> {
    /// The scopes, each behind the one around it.
    pub scopes: MaxLen<RefVec<'i, WaveScope<'i>>, WAVE_SCOPES_MAX>,
    /// The signals of the whole file.
    pub signals: Count<Item, u64>,
    /// The most signals that are taken in at once.
    pub signals_max: Count<Item, u32>,
    /// Whether scopes deep in others are left out of the list. The signals in them count for the scope around them.
    pub is_folded: bool,
}

/// A scope of a file: a module, an entity, a process.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct WaveScope<'i> {
    /// Its name with those of the scopes around it: `top.cpu.alu`.
    pub path: MaxLen<&'i str, WAVE_PATH_MAX>,
    /// How many scopes are around it.
    pub depth: Count<Item, u8>,
    /// The signals in it and in the scopes inside it.
    pub signals: Count<Item, u64>,
}
