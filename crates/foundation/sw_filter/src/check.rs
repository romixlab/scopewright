//! What a filter asks of single names, and what one walk over an item answers.

use crate::leaf::{Leaf, Values};
use crate::value::{Compare, Literal, Span, Value, bytes_of};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use ww_si::Index;
use ww_si::units::Item;

/// What a filter asks of one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    /// The layer, the field, or the name several fields share.
    pub name: String,
    /// The field holds whole numbers alone.
    pub is_whole: bool,
    /// What it has to be.
    pub asks: Asks,
}

/// What the layer or the fields of a name have to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asks {
    /// There; a flag also set.
    There,
    /// So compared with a value.
    Is(Compare, Literal),
    /// In one of these spans.
    In(Vec<Span>),
    /// Bytes with these in a row, or a text with this one in it.
    Contains(Vec<u8>),
}

impl Asks {
    /// Whether a field of `value` is what the check looks for. For [Compare::Unequal] that is an equal one, which fails it.
    fn finds(&self, value: &Value<'_>) -> bool {
        match self {
            Self::There => *value != Value::Flag(false),
            Self::Is(compare, literal) => literal.stands(value).is_some_and(|order| compare.finds(order)),
            Self::In(spans) => spans.iter().any(|span| span.holds(value)),
            // every text has the empty one in it
            Self::Contains(part) => {
                bytes_of(value).is_some_and(|all| part.is_empty() || all.windows(part.len()).any(|window| window == part))
            }
        }
    }
}

/// What an item has of the names a filter asks for: it takes the fields of the item in one walk.
///
/// [Self::clear] readies it for the next item, so a walk over many takes no memory for each.
#[derive(Debug)]
pub struct Found<'f> {
    checks: &'f [Check],
    /// One for each check.
    states: Vec<State>,
    leaves: &'f [Leaf],
    /// One for each leaf.
    values: Vec<Values>,
}

/// What was found for a check so far.
#[derive(Debug, Clone, Copy, Default)]
struct State {
    /// A field of its name was there.
    is_there: bool,
    /// One was what it looks for.
    is_found: bool,
}

impl<'f> Found<'f> {
    /// Nothing of an item yet for `checks` and `leaves`.
    pub(crate) fn new(checks: &'f [Check], leaves: &'f [Leaf]) -> Self {
        Self {
            checks,
            states: vec![State::default(); checks.len()],
            leaves,
            values: leaves.iter().map(Values::of).collect(),
        }
    }

    /// Forgets the item: the next one is told from here on.
    pub fn clear(&mut self) {
        self.states.fill(State::default());
        self.values.iter_mut().for_each(Values::clear);
    }

    /// What the leaf `nth` says of the item.
    pub(crate) fn asks(&self, nth: Index<Item, u32>) -> Option<bool> {
        self.leaves.get(nth.get() as usize)?.passes(self.values.get(nth.get() as usize)?)
    }

    /// Whether the item passes the check `nth`.
    pub(crate) fn passes(&self, nth: Index<Item, u32>) -> bool {
        let (Some(check), Some(state)) = (self.checks.get(nth.get() as usize), self.states.get(nth.get() as usize)) else {
            return false;
        };
        match check.asks {
            // a name of several fields is unequal where all of them are
            Asks::Is(Compare::Unequal, _) => state.is_there && !state.is_found,
            _ => state.is_found,
        }
    }

    /// The item has the layer `name`.
    pub fn layer(&mut self, name: &str) {
        for (check, state) in self.checks.iter().zip(&mut self.states) {
            state.is_found |= check.asks == Asks::There && check.name == name;
        }
    }

    /// The item has a field of `value`, which `is_called` knows by each of its names.
    pub fn field(&mut self, is_called: impl Fn(&str) -> bool, value: &Value<'_>) {
        for (check, state) in self.checks.iter().zip(&mut self.states) {
            if is_called(&check.name) {
                state.is_there = true;
                state.is_found = state.is_found || check.asks.finds(value);
            }
        }
        for (leaf, values) in self.leaves.iter().zip(&mut self.values) {
            values.field(leaf, &is_called, value);
        }
    }

    /// The item has the field `name` of `value`.
    pub fn named(&mut self, name: &str, value: &Value<'_>) {
        self.field(|asked| asked == name, value);
    }
}
