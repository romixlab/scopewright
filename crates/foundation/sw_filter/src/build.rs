//! What a language makes a filter with.

use crate::check::{Asks, Check, Found};
use crate::value::Kind;
use crate::{COMPARISONS_MAX, Filter, FilterError, Named};
use alloc::borrow::ToOwned as _;
use alloc::boxed::Box;
use alloc::format;
use alloc::vec::Vec;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// Makes a filter, one check after another.
#[derive(Debug, Default)]
pub struct Builder {
    checks: Vec<Check>,
    /// How many comparisons were counted.
    comparisons: usize,
}

/// A check of the filter it was made for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nth(pub(crate) Index<Item, usize>);

/// What an item has to be. Who makes one limits how deep it lies in another to [DEPTH_MAX](crate::DEPTH_MAX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Test {
    /// It passes this check, one [Builder::check] made.
    Passes(Nth),
    /// It does not pass this.
    Not(Box<Test>),
    /// It passes each of these.
    All(Vec<Test>),
    /// It passes at least one of these.
    Any(Vec<Test>),
}

impl Test {
    /// Whether the item that `found` is of passes.
    pub(crate) fn holds(&self, found: &Found<'_>) -> bool {
        match self {
            Self::Passes(Nth(nth)) => found.passes(*nth),
            Self::Not(test) => !test.holds(found),
            Self::All(tests) => tests.iter().all(|test| test.holds(found)),
            Self::Any(tests) => tests.iter().any(|test| test.holds(found)),
        }
    }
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
        let nth = Nth(Index::new(self.checks.len()));
        let is_whole = matches!(named, Named::Field(Kind::Natural | Kind::Whole | Kind::Flag));
        self.checks.push(Check { name: name.to_owned(), is_whole, asks });
        Test::Passes(nth)
    }

    /// The filter that passes the items of `test`, made of the checks of this builder.
    #[must_use]
    pub fn build(self, test: Test) -> Filter {
        Filter { test: Some(test), checks: self.checks }
    }
}
