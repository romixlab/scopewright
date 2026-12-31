//! The parts of a filter that a language works out itself, for what is no test of one field: `a + b > 3`.
//!
//! One is asked last, and only about an item that the checks do not settle: it costs far more than they do.

use crate::value::Value;
use alloc::borrow::ToOwned as _;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// Most values of one name that an item has and a leaf is asked with.
const VALUES_MAX: usize = 8;
/// Most ways to pick one value for each name of a leaf: it is asked once for each.
const PICKS_MAX: usize = 16;

/// The value of a field, kept until the walk over its item is over.
#[derive(Debug, Clone, PartialEq)]
pub enum Held {
    /// A whole number.
    Whole(i128),
    /// A number.
    Real(f64),
    /// A yes or no.
    Flag(bool),
    /// Bytes, or an address as it is on the wire.
    Bytes(Vec<u8>),
    /// A text.
    Text(String),
}

impl Held {
    /// `value` kept; `None` for a group, which has none.
    fn of(value: &Value<'_>) -> Option<Self> {
        Some(match value {
            Value::Whole(number) => Self::Whole(*number),
            Value::Real(number) => Self::Real(*number),
            Value::Flag(flag) => Self::Flag(*flag),
            Value::Bytes(bytes) => Self::Bytes((*bytes).to_owned()),
            Value::Text(text) => Self::Text((*text).to_owned()),
            Value::Group => return None,
        })
    }
}

/// A part of a filter that its language works out.
pub trait Evaluate: Send + Sync {
    /// Whether an item with `values` passes, one for each name in the order they were given; `None` where that cannot be
    /// worked out, as for a text minus a number.
    fn passes(&self, values: &[&Held]) -> Option<bool>;
}

/// A leaf of a filter, with the names it reads.
#[derive(Clone)]
pub(crate) struct Leaf {
    pub names: Vec<String>,
    /// It is an unequal: as for a check, no value of a name that several fields share may then be equal.
    pub is_unequal: bool,
    pub evaluate: Arc<dyn Evaluate>,
}

impl PartialEq for Leaf {
    fn eq(&self, other: &Self) -> bool {
        self.names == other.names && core::ptr::addr_eq(Arc::as_ptr(&self.evaluate), Arc::as_ptr(&other.evaluate))
    }
}

impl Eq for Leaf {}

impl core::fmt::Debug for Leaf {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Leaf").field("names", &self.names).finish_non_exhaustive()
    }
}

/// The values an item has of the names of a leaf.
#[derive(Debug)]
pub(crate) struct Values {
    /// One list for each name.
    each: Vec<Vec<Held>>,
    /// A name had more than [VALUES_MAX].
    is_cut: bool,
}

impl Values {
    pub(crate) fn of(leaf: &Leaf) -> Self {
        Self { each: vec![Vec::new(); leaf.names.len()], is_cut: false }
    }

    pub(crate) fn clear(&mut self) {
        self.each.iter_mut().for_each(Vec::clear);
        self.is_cut = false;
    }

    /// The item has a field of `value`, which `is_called` knows by each of its names.
    pub(crate) fn field(&mut self, leaf: &Leaf, is_called: &impl Fn(&str) -> bool, value: &Value<'_>) {
        for (name, values) in leaf.names.iter().zip(&mut self.each) {
            if !is_called(name) {
                continue;
            }
            if values.len() < VALUES_MAX {
                values.extend(Held::of(value));
            } else {
                self.is_cut = true;
            }
        }
    }
}

impl Leaf {
    /// Whether an item with `values` passes; `None` where that cannot be worked out. An item that lacks a name does not.
    pub(crate) fn passes(&self, values: &Values) -> Option<bool> {
        if values.each.iter().any(Vec::is_empty) {
            return Some(false);
        }
        let picks = values.each.iter().try_fold(1_usize, |picks, values| picks.checked_mul(values.len()));
        let picks = picks.filter(|picks| *picks <= PICKS_MAX && !values.is_cut)?;
        let mut is_answered = false;
        for nth in 0..picks {
            // a value that the leaf cannot be worked out with is of no kind it compares, as for a check
            let Some(passes) = self.evaluate.passes(&picked(&values.each, nth)) else {
                continue;
            };
            if passes != self.is_unequal {
                return Some(passes);
            }
            is_answered = true;
        }
        is_answered.then_some(self.is_unequal)
    }
}

/// The way `nth` to pick one of each of `values`, none of which is empty.
fn picked(values: &[Vec<Held>], nth: usize) -> Vec<&Held> {
    let mut left = nth;
    let one = |values: &Vec<Held>| {
        let at = left % values.len();
        left /= values.len();
        at
    };
    let places: Vec<usize> = values.iter().map(one).collect();
    values.iter().zip(places).filter_map(|(values, at)| values.get(at)).collect()
}
