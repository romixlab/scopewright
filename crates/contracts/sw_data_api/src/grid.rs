//! Grids without time: a quantity over axes of its own, read as a box of cells.

use crate::table::{DATA_NAME_MAX, UNIT_MAX};
use sw_api_types::DataRef;
#[cfg(feature = "std")]
use sw_api_types::DataRefOwned;
use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// Most axes of a grid.
pub const AXES_MAX: usize = 31;
/// Most places of an axis a call lists one by one, and most a description or a box answers.
pub const PLACES_LISTED_MAX: usize = 4096;
/// Most cells one box answers.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const CELLS_MAX: usize = 4096;

/// Where the places of an axis are, in its unit.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq), ww_repr = unib32)]
pub enum AxisPlaces<'i> {
    /// Place n is at `first` + n × `step`.
    Regular {
        /// Where the first is.
        first: f64,
        /// How far each is from the one before, not 0.
        step: f64,
        /// How many there are, at least 1.
        count: Count<Item, u32>,
    },
    /// One value per place, rising or falling: 0.05, 0.25, 0.375.
    Listed(MaxLen<RefVec<'i, f64>, PLACES_LISTED_MAX>),
}

/// An axis to make: `load current`, 24 places from 0.05 to 3 `A`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct NewAxis<'i> {
    /// Its name, unlike every other axis'.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The symbol of its unit; empty for none.
    pub unit: MaxLen<&'i str, UNIT_MAX>,
    /// Where its places are.
    pub places: AxisPlaces<'i>,
}

/// An axis as an entry's description has it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct AxisInfo<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The symbol of its unit; empty for none.
    pub unit: MaxLen<&'i str, UNIT_MAX>,
    /// How many places it has.
    pub count: Count<Item, u32>,
    /// Where its first place is.
    pub first: f64,
    /// Where its last place is.
    pub last: f64,
    /// Whether every step is the same.
    pub is_regular: bool,
}

/// What the cells of a grid are: `efficiency` in `%`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Quantity<'i> {
    /// Its name.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// The symbol of its unit; empty for none.
    pub unit: MaxLen<&'i str, UNIT_MAX>,
}

/// The places of one axis a box takes.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct AxisSpan {
    /// The first place, 0 the axis' first.
    pub from: Index<Item, u32>,
    /// The place after the last; `None` for the axis' end.
    pub to: Option<Index<Item, u32>>,
    /// The most places wanted along it, at least 1: more are reduced to that many, each the mean of its cells.
    pub at_most: Count<Item, u32>,
}

/// Which cells `data.cells` answers.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct BoxQuery<'i> {
    /// The grid.
    pub at: DataRef<'i>,
    /// What to take of each axis, in the grid's order; none for all of every axis, reduced until it fits.
    pub spans: MaxLen<RefVec<'i, AxisSpan>, AXES_MAX>,
}

/// The places of one axis in the box answered.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct BoxAxis<'i> {
    /// The axis' name.
    pub name: MaxLen<&'i str, DATA_NAME_MAX>,
    /// Where its places in the box are, in the axis' unit; a reduced one is at the middle of those it stands for.
    pub places: MaxLen<RefVec<'i, f64>, PLACES_LISTED_MAX>,
    /// How many of the grid's places one of these stands for, the last perhaps for fewer.
    pub reduced: Count<Item, u32>,
}

/// A box of a grid.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct CellBox<'i> {
    /// Its axes in the grid's order.
    pub axes: MaxLen<RefVec<'i, BoxAxis<'i>>, AXES_MAX>,
    /// Its cells, the last axis the fastest; `None` for a missing one.
    pub cells: MaxLen<RefVec<'i, Option<f64>>, CELLS_MAX>,
    /// How many cells asked for the box leaves out, as more than [CELLS_MAX] were asked for.
    pub left_out: Count<Item, u64>,
    /// Where the first axis goes on, for `from` of its span; `None` when nothing was left out.
    pub next: Option<Index<Item, u32>>,
}
