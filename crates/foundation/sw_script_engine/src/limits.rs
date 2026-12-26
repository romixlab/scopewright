//! What one script may use. Every engine is made with a [Limits], none without, and there is no default: how much is
//! right depends on what the script is for.

use ww_si::Count;
use ww_si::units::{Byte, Item, Step};

/// Steps of the language's machine.
pub type Steps = Count<Step, u64>;

/// The limits of one script, those the language itself holds. The most steps are the [crate::Meter]'s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Deepest call of a function in a function.
    pub calls_max: Count<Item, u32>,
    /// Longest text.
    pub text_max: Count<Byte, u32>,
    /// Longest list, and longest run of bytes: Rhai counts bytes as the items of a list.
    pub list_max: Count<Item, u32>,
    /// Most entries of a map.
    pub map_max: Count<Item, u32>,
    /// Most variables at once.
    pub variables_max: Count<Item, u32>,
    /// Most functions in a text.
    pub functions_max: Count<Item, u32>,
    /// Deepest nesting of an expression.
    pub nesting_max: Count<Item, u32>,
}
