//! The core of every filter of items (TL-380): tests of the named fields of an item, joined by and, or, not, all
//! answered in one walk over it.
//!
//! It knows no language and no item. A [Builder] makes a [Filter] from what a text says, checked against the [Names] of the
//! items: `sw_script_rhai` reads one expression of the scripts' language, `sw_net` the display filters of packets.
//! [Found] takes the fields of one item, [Filter::holds] tells whether it passes.
//!
//! A field that an item does not have passes no comparison, not even an unequal one; the `not` of a comparison does pass
//! such an item. A name several fields share, as `udp.port`, is unequal where none of them is equal, and passes any other
//! comparison where one of them passes it.
//!
//! What is no test of one field, as `a + b > 3`, is a leaf that its language works out through [Evaluate]. It is asked
//! only about an item that the checks do not settle, by the same rules.

#![no_std]

extern crate alloc;

mod build;
mod check;
mod leaf;
mod range;
mod value;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use check::Check;
use leaf::Leaf;
use ww_si::Bytes;

pub use build::{Builder, Nth, NthLeaf, Test};
pub use check::{Asks, Found};
pub use leaf::{Evaluate, Held};
pub use range::NumberRange;
pub use value::{Compare, Kind, Literal, Real, Span, Value, bytes, expected};

/// Longest text of a filter, in bytes.
pub const TEXT_MAX: usize = 1024;
/// Most parentheses and `not` in one another: each is a call within a call.
pub const DEPTH_MAX: usize = 32;
/// Most comparisons of one filter; each value of a set is one, and each name alone.
pub const COMPARISONS_MAX: usize = 128;

/// The names a filter may use.
pub trait Names {
    /// What `name` stands for; `None` where no item has a field or a layer of that name.
    fn find(&self, name: &str) -> Option<Named>;
}

/// What a name stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    /// A part of an item that is there or not, without a value.
    Layer,
    /// A field with a value of this kind.
    Field(Kind),
}

impl Named {
    /// The kind of value that `name`, which stands for this, has.
    ///
    /// # Errors
    ///
    /// Why it has none, in a sentence.
    pub fn with_value(self, name: &str) -> Result<Kind, String> {
        match self {
            Self::Layer => Err(format!("{name} is a layer, which has no value")),
            Self::Field(Kind::Group) => Err(format!("{name} is a group of fields, which has no value")),
            Self::Field(kind) => Ok(kind),
        }
    }
}

/// Why a text is no filter that runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// It is no filter.
    Wrong {
        /// Where, in bytes from its first.
        at: Bytes<u32>,
        /// Why, in a sentence.
        why: String,
    },
    /// It is one, but this version cannot run a part of it.
    NotYet {
        /// Where, in bytes from its first.
        at: Bytes<u32>,
        /// Which part.
        what: &'static str,
    },
}

impl FilterError {
    /// The text is no filter for what stands at the byte `at`.
    pub fn wrong(at: Bytes<u32>, why: impl Into<String>) -> Self {
        Self::Wrong { at, why: why.into() }
    }

    /// Where in the text it is, in bytes from its first.
    #[must_use]
    pub const fn at(&self) -> Bytes<u32> {
        match self {
            Self::Wrong { at, .. } | Self::NotYet { at, .. } => *at,
        }
    }
}

impl core::fmt::Display for FilterError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Wrong { at, why } => write!(f, "no filter, at byte {}: {why}", at.get()),
            Self::NotYet { at, what } => write!(f, "this version does not filter by {what} yet, at byte {}", at.get()),
        }
    }
}

impl core::error::Error for FilterError {}

/// A filter over the fields of an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filter {
    /// What an item has to be; none passes every item.
    test: Option<Test>,
    /// What the test asks of single names, all answered by one walk over an item.
    checks: Vec<Check>,
    /// What the test asks of its language.
    leaves: Vec<Leaf>,
}

impl Filter {
    /// Whether it passes every item, as an empty text does.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.test.is_none()
    }

    /// The names it asks for, one for each comparison and each use in a leaf.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let of_leaves = self.leaves.iter().flat_map(|leaf| &leaf.names);
        self.checks.iter().map(|check| &check.name).chain(of_leaves).map(String::as_str)
    }

    /// Whether its language works out a part of it, which takes far longer than the checks.
    #[must_use]
    pub const fn is_slow(&self) -> bool {
        !self.leaves.is_empty()
    }

    /// What takes the fields of an item, none told yet.
    #[must_use]
    pub fn found(&self) -> Found<'_> {
        Found::new(&self.checks, &self.leaves)
    }

    /// Whether the item whose fields `found` took passes; `found` is of this filter. `None` where its language cannot work
    /// that out.
    #[must_use]
    pub fn judge(&self, found: &Found<'_>) -> Option<bool> {
        self.test.as_ref().map_or(Some(true), |test| test.judge(found))
    }

    /// Whether the item passes for certain: [Self::judge], with an item that cannot be judged as one that does not.
    #[must_use]
    pub fn holds(&self, found: &Found<'_>) -> bool {
        self.judge(found) == Some(true)
    }

    /// The range of one number that it is; `None` for any other filter.
    #[must_use]
    pub fn range(&self) -> Option<NumberRange<'_>> {
        range::of(self.test.as_ref()?, &self.checks)
    }
}
