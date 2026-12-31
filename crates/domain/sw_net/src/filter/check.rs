//! What a filter asks of single names, and what one walk over a frame answers.

use super::value::{Compare, Literal, Span, bytes_of};
use sw_dissect::{Dissector, Field, Place, Sink, Value};
use ww_si::Index;
use ww_si::units::Item;

/// What a filter asks of one name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Check {
    /// The layer, the field, or the name several fields share.
    pub name: String,
    /// What it has to be.
    pub asks: Asks,
}

/// What the layer or the fields of a name have to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asks {
    /// There; a flag also set.
    There,
    /// So compared with a value.
    Is(Compare, Literal),
    /// In one of these spans.
    In(Vec<Span>),
    /// Bytes with these in a row.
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

/// What a frame has of the names the checks ask for: the listener of the one walk over it.
pub(super) struct Found<'f> {
    checks: &'f [Check],
    /// One for each check.
    states: Vec<State>,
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
    /// What every frame has for `checks` before it is read: the layer `frame`.
    pub(super) fn new(checks: &'f [Check]) -> Self {
        let mut found = Self { checks, states: vec![State::default(); checks.len()] };
        found.layer("frame");
        found
    }

    /// Whether the frame passes the check `nth`.
    pub(super) fn passes(&self, nth: Index<Item, u16>) -> bool {
        let nth = usize::from(nth.get());
        let (Some(check), Some(state)) = (self.checks.get(nth), self.states.get(nth)) else {
            return false;
        };
        match check.asks {
            // a name of several fields is unequal where all of them are
            Asks::Is(Compare::Unequal, _) => state.is_there && !state.is_found,
            _ => state.is_found,
        }
    }

    /// The frame has the layer `name`.
    fn layer(&mut self, name: &str) {
        for (check, state) in self.checks.iter().zip(&mut self.states) {
            state.is_found |= check.asks == Asks::There && check.name == name;
        }
    }
}

impl Sink for Found<'_> {
    fn enter(&mut self, dissector: &'static Dissector, _: usize) {
        self.layer(dissector.name);
    }

    fn field(&mut self, field: &'static Field, _: Place, value: Value<'_>) {
        for (check, state) in self.checks.iter().zip(&mut self.states) {
            if field.is_called(&check.name) {
                state.is_there = true;
                state.is_found = state.is_found || check.asks.finds(&value);
            }
        }
    }
}
