//! What a decoder or an analysis written as a script writes (SCR-1, SCR-4, DEC-6): one item of any protocol.
//!
//! The payload is a [ScriptItem] in shrink_wrap bytes: a title and named values, so the timeline, the table and the
//! search show it without knowing the script.

use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const SCRIPT_ITEM_PATH: &str = "script::ScriptItem";

/// The dimension that only the tracks a script or an agent made have: the nonce of their run, which tells the tracks of
/// two calls apart.
pub const MADE_DIMENSION: &str = "made";

/// Longest title of an item, in bytes.
pub const TITLE_MAX: usize = 128;
/// Most named values of an item.
pub const VALUES_MAX: usize = 32;
/// Longest name of a value, in bytes.
pub const NAME_MAX: usize = 48;
/// Longest text of a value, in bytes.
pub const TEXT_MAX: usize = 256;
/// Longest unit of a number, in bytes.
pub const UNIT_MAX: usize = 24;
/// Most bytes an item holds, as many as one part of an I2C transaction.
pub const BYTES_MAX: usize = crate::i2c::PART_BYTES_MAX;

/// One item a script wrote.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ScriptItem<'i> {
    /// What it is, in a word or a few: `GPGGA`.
    pub title: MaxLen<&'i str, TITLE_MAX>,
    /// What a check of it said, a checksum for one.
    pub verdict: Verdict,
    /// Its values, in the order the script named them.
    pub values: MaxLen<RefVec<'i, ScriptField<'i>>, VALUES_MAX>,
    /// The bytes it was read from; none when the script gave none.
    pub bytes: MaxLen<RefVec<'i, u8>, BYTES_MAX>,
}

/// What a check of an item said.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Verdict {
    /// The script checked nothing.
    Unchecked,
    /// It is as it should be.
    Ok,
    /// It is not: a wrong checksum, a value out of its range.
    Bad,
}

/// One named value of an item.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ScriptField<'i> {
    /// Its name: `latitude`.
    pub name: MaxLen<&'i str, NAME_MAX>,
    /// Its value.
    pub value: FieldValue<'i>,
}

/// The value of a [ScriptField].
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum FieldValue<'i> {
    /// Yes or no.
    Flag(bool),
    /// A whole number, with its unit; an empty one for a plain number.
    Integer {
        /// The number.
        value: i64,
        /// Its unit: `B`.
        unit: MaxLen<&'i str, UNIT_MAX>,
    },
    /// A number, with its unit; an empty one for a ratio.
    Number {
        /// The number.
        value: f64,
        /// Its unit: `V`.
        unit: MaxLen<&'i str, UNIT_MAX>,
    },
    /// A text.
    Text(MaxLen<&'i str, TEXT_MAX>),
}
