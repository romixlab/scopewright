//! What a language makes a filter with.

use crate::check::{Asks, Check, Found};
use crate::leaf::{Evaluate, Leaf};
use crate::value::Kind;
use crate::{COMPARISONS_MAX, Filter, FilterError, Named};
use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// Makes a filter, one check after another.
#[derive(Debug, Default)]
pub struct Builder {
    checks: Vec<Check>,
    leaves: Vec<Leaf>,
    /// How many comparisons were counted.
    comparisons: usize,
}

/// A check of the filter it was made for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nth(pub(crate) Index<Item, u32>);

/// A leaf of the filter it was made for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NthLeaf(pub(crate) Index<Item, u32>);

/// What an item has to be. Who makes one limits how deep it lies in another to [DEPTH_MAX](crate::DEPTH_MAX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    /// It passes this check, one [Builder::check] made.
    Passes(Nth),
    /// The language says so of it, by the leaf that [Builder::leaf] made.
    Asks(NthLeaf),
    /// It does not pass this.
    Not(Box<Test>),
    /// It passes each of these.
    All(Vec<Test>),
    /// It passes at least one of these.
    Any(Vec<Test>),
}

impl Test {
    /// Whether the item that `found` is of passes; `None` where a leaf that decides it does not know.
    pub(crate) fn judge(&self, found: &Found<'_>) -> Option<bool> {
        // no leaf is asked where the checks settle it
        self.checked(found).or_else(|| match self {
            Self::Passes(_) => None,
            Self::Asks(NthLeaf(nth)) => found.asks(*nth),
            Self::Not(test) => test.judge(found).map(|passes| !passes),
            Self::All(tests) => joined(tests, false, |test| test.judge(found)),
            Self::Any(tests) => joined(tests, true, |test| test.judge(found)),
        })
    }

    /// The same by the checks alone; `None` where they do not settle it.
    fn checked(&self, found: &Found<'_>) -> Option<bool> {
        match self {
            Self::Passes(Nth(nth)) => Some(found.passes(*nth)),
            Self::Asks(_) => None,
            Self::Not(test) => test.checked(found).map(|passes| !passes),
            Self::All(tests) => joined(tests, false, |test| test.checked(found)),
            Self::Any(tests) => joined(tests, true, |test| test.checked(found)),
        }
    }
}

/// What `tests` give together: `ends` as soon as `each` gives that for one, whatever the others are.
fn joined(tests: &[Test], ends: bool, each: impl Fn(&Test) -> Option<bool>) -> Option<bool> {
    let mut all = Some(!ends);
    for test in tests {
        match each(test) {
            Some(passes) if passes == ends => return Some(ends),
            Some(_) => {}
            None => all = None,
        }
    }
    all
}

/// The place of what is added next to `list`. A filter ends long before the places do, by [COMPARISONS_MAX].
fn next_of<T>(list: &[T]) -> Index<Item, u32> {
    Index::new(u32::try_from(list.len()).expect("a filter has at most COMPARISONS_MAX parts"))
}

impl Builder {
    /// Counts a comparison, which stands at the byte `at`: each value of a set is one, and each name alone.
    ///
    /// # Errors
    ///
    /// When the filter has [COMPARISONS_MAX] already.
    pub fn count(&mut self, at: Bytes<u32>) -> Result<(), FilterError> {
        if self.comparisons >= COMPARISONS_MAX {
            let why = format!("a filter has at most {COMPARISONS_MAX} comparisons, each value of a set is one");
            return Err(FilterError::wrong(at, why));
        }
        self.comparisons += 1;
        Ok(())
    }

    /// The test that `name`, which stands for `named`, is what `asks` says.
    pub fn check(&mut self, name: &str, named: Named, asks: Asks) -> Test {
        let nth = Nth(next_of(&self.checks));
        let is_whole = matches!(named, Named::Field(Kind::Natural | Kind::Whole | Kind::Flag));
        self.checks.push(Check { name: name.to_owned(), is_whole, asks });
        Test::Passes(nth)
    }

    /// The test that `evaluate` works out from a value of each of `names`; `is_unequal` where it tells whether two values
    /// differ, which holds for a name of several fields only where all of them do.
    pub fn leaf(&mut self, names: Vec<String>, is_unequal: bool, evaluate: Arc<dyn Evaluate>) -> Test {
        let nth = NthLeaf(next_of(&self.leaves));
        self.leaves.push(Leaf { names, is_unequal, evaluate });
        Test::Asks(nth)
    }

    /// The filter that passes the items of `test`, made of the checks and leaves of this builder.
    #[must_use]
    pub fn build(self, test: Test) -> Filter {
        Filter { test: Some(test), checks: self.checks, leaves: self.leaves }
    }
}
