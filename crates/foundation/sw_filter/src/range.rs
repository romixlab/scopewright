//! A filter as a plain range of one number, which others judge without this language.

use crate::Test;
use crate::build::Nth;
use crate::check::{Asks, Check};
use crate::value::{Compare, Literal, Span, near};
use ww_si::Index;
use ww_si::units::Item;

/// The most a whole number is where each up to it is an `f64` too.
const EXACT_MAX: i128 = 1 << 53;

/// The numbers a filter lets through in one field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberRange<'f> {
    /// The name of the field.
    pub name: &'f str,
    /// A number passes only over this; `None`: no lower bound.
    pub above: Option<f64>,
    /// A number passes only under this; `None`: no upper bound.
    pub below: Option<f64>,
}

/// The range that `test` over `checks` is; `None` where it is none, or lets nothing through.
pub(crate) fn of<'f>(test: &Test, checks: &'f [Check]) -> Option<NumberRange<'f>> {
    let one = |nth: &Index<Item, u32>| of_check(checks.get(nth.get() as usize)?);
    let range = match test {
        Test::Passes(Nth(nth)) => one(nth)?,
        Test::All(tests) => {
            let mut ranges = tests.iter().map(|test| match test {
                Test::Passes(Nth(nth)) => one(nth),
                _ => None,
            });
            let first = ranges.next()??;
            ranges.try_fold(first, |range, next| both(range, next?))?
        }
        Test::Not(_) | Test::Any(_) | Test::Asks(_) => return None,
    };
    let holds_some = range.above.zip(range.below).is_none_or(|(above, below)| above < below);
    holds_some.then_some(range)
}

/// What both ranges let through; `None` for ranges of two fields.
fn both<'f>(one: NumberRange<'f>, other: NumberRange<'f>) -> Option<NumberRange<'f>> {
    let tighter = |one: Option<f64>, other: Option<f64>, pick: fn(f64, f64) -> f64| match (one, other) {
        (Some(one), Some(other)) => Some(pick(one, other)),
        (one, other) => one.or(other),
    };
    (one.name == other.name).then(|| NumberRange {
        name: one.name,
        above: tighter(one.above, other.above, f64::max),
        below: tighter(one.below, other.below, f64::min),
    })
}

/// The range that `check` is.
fn of_check(check: &Check) -> Option<NumberRange<'_>> {
    let under = |literal: &Literal| Some(before(number(literal)?, check.is_whole));
    let over = |literal: &Literal| Some(after(number(literal)?, check.is_whole));
    let (above, below) = match &check.asks {
        Asks::Is(Compare::Less, literal) => (None, Some(number(literal)?)),
        Asks::Is(Compare::Greater, literal) => (Some(number(literal)?), None),
        Asks::Is(Compare::AtMost, literal) => (None, Some(over(literal)?)),
        Asks::Is(Compare::AtLeast, literal) => (Some(under(literal)?), None),
        Asks::Is(Compare::Equal, literal) => (Some(under(literal)?), Some(over(literal)?)),
        Asks::In(spans) => match spans.as_slice() {
            [Span::One(literal)] => (Some(under(literal)?), Some(over(literal)?)),
            [Span::Range(low, high)] => (Some(under(low)?), Some(over(high)?)),
            _ => return None,
        },
        Asks::Is(Compare::Unequal, _) | Asks::There | Asks::Contains(_) => return None,
    };
    Some(NumberRange { name: &check.name, above, below })
}

/// The number `literal` is, where an `f64` holds it exactly.
fn number(literal: &Literal) -> Option<f64> {
    match literal {
        Literal::Whole(number) if (-EXACT_MAX..=EXACT_MAX).contains(number) => Some(near(*number)),
        Literal::Real(number) => Some(number.get()),
        Literal::Whole(_) | Literal::Bytes(_) | Literal::Network { .. } => None,
    }
}

/// The last number before `number` that a field may hold.
fn before(number: f64, is_whole: bool) -> f64 {
    if is_whole { number - 1.0 } else { number.next_down() }
}

/// The first number after `number` that a field may hold.
fn after(number: f64, is_whole: bool) -> f64 {
    if is_whole { number + 1.0 } else { number.next_up() }
}
