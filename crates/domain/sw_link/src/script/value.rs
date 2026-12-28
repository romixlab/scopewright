//! A value of a script on its way between the app and the script's process.
//!
//! A value holds values. It travels as the flat list of its nodes, so reading one that a script made takes no
//! recursion, however deep it says it is nested.

use ww_api::prelude::*;
use ww_self::{OriginDef, OriginDefOwned};
use ww_si::exact_units::Magnitude;
use ww_si::units::Item;
use ww_si::ww_numeric::{NumericBaseType, NumericValue};
use ww_si::{Count, Nanos, Prefix, SIExpr, SIExprOwned};

/// Most nodes of one value: each value in it is one, and so is each name in a map.
pub const NODES_MAX: usize = 1_000_000;

/// A value: its nodes, each before those it holds.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Flat<'i> {
    /// The first is the value itself. The reader checks that the others are those it holds, no more and no fewer.
    pub nodes: MaxLen<RefVec<'i, Node<'i>>, NODES_MAX>,
}

/// One node of a [Flat].
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Node<'i> {
    /// Nothing.
    Unit,
    /// Yes or no.
    Flag(bool),
    /// A whole number.
    Integer(i64),
    /// A number.
    Float(f64),
    /// A text, or a name in a map.
    Text(&'i str),
    /// Bytes.
    Bytes(RefVec<'i, u8>),
    /// A list; its values follow.
    List {
        /// How many.
        count: Count<Item, u32>,
    },
    /// Values by name; each name follows as a [Node::Text], with its value after it.
    Map {
        /// How many names.
        count: Count<Item, u32>,
    },
    /// A number with its unit.
    Quantity(RefBox<'i, Number<'i>>),
    /// A point on the session's timeline.
    Time(Nanos<i64>),
    /// A list of nothing but [Node::Float]s, in one node.
    Floats(MaxLen<RefVec<'i, f64>, NODES_MAX>),
}

/// A number with its unit, with all that tells how it is shown and converted.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Number<'i> {
    /// The scale of the number.
    pub scale: Scale<'i>,
    /// The number.
    pub value: NumericValue,
    /// Its unit.
    pub unit: Unit<'i>,
    /// How its type stores it, for one that says so.
    pub storage: Option<Stored>,
    /// Where it is counted from, for a point such as a temperature in °C.
    pub origin: Option<OriginDef<'i>>,
}

/// The scale of a [Number].
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Scale<'i> {
    /// A prefix: the `m` of `mV`.
    Prefix(Prefix),
    /// Any other factor.
    Exact {
        /// Written before the unit's symbol, or empty.
        symbol: &'i str,
        /// The factor.
        magnitude: Magnitude,
    },
}

/// The unit of a [Number].
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Unit<'i> {
    /// One with a dimension.
    Known(SIExpr<'i>),
    /// One of which only the name is known.
    Named(&'i str),
}

/// The number type of a [Number] and its bounds.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, PartialEq))]
pub struct Stored {
    /// The number type.
    pub base: NumericBaseType,
    /// The least number.
    pub min: Option<End>,
    /// The greatest number.
    pub max: Option<End>,
    /// Whether it may be NaN.
    pub is_nan_allowed: bool,
    /// Whether it must be finite.
    pub is_finite: bool,
}

/// An end of the bounds of a [Stored].
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq), ww_repr = u4)]
pub enum End {
    /// Of whole numbers.
    Integer(i128),
    /// Of floats.
    Float(f64),
}
