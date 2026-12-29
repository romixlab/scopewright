//! The columns of the summary as they are gathered, each under a name of its own.

use crate::hand::unused;
use eventfull_dataset::{Column, ColumnKind, Columns, Conditions, DatasetError, HeldTable, Role, Unit, Values};
use std::sync::Arc;
use sw_items::recipe::RecipeMeasure;

/// Longest name a column gets before what it is a number of is added, in bytes.
const NAME_BYTES_MAX: usize = 200;

/// The columns gathered so far.
#[derive(Debug, Default)]
pub(super) struct Gathered {
    names: Vec<String>,
    columns: Vec<Column>,
    cells: Vec<Values>,
}

impl Gathered {
    /// No column yet; none that is added gets one of the names `kept`.
    pub(super) fn keeping(kept: &[&str]) -> Self {
        Self {
            names: kept.iter().map(|name| (*name).to_owned()).collect(),
            ..Self::default()
        }
    }

    /// A name about `name` that no other column has.
    fn named(&mut self, name: &str) -> String {
        let name = unused(&name[..name.floor_char_boundary(NAME_BYTES_MAX)], &self.names);
        self.names.push(name.clone());
        name
    }

    fn push(&mut self, column: Column, cells: Values) {
        self.columns.push(column);
        self.cells.push(cells);
    }

    /// Adds a column of texts under a name that was kept for it.
    pub(super) fn add_kept(&mut self, column: Column, texts: Vec<Option<String>>) {
        self.push(column, texts_of(texts));
    }

    /// Puts a column of texts under a name that was kept for it behind the first one.
    pub(super) fn put_second(&mut self, column: Column, texts: Vec<Option<String>>) {
        let after_first = self.columns.len().min(1);
        self.columns.insert(after_first, column);
        self.cells.insert(after_first, texts_of(texts));
    }

    /// Adds a column of texts.
    pub(super) fn add_texts(&mut self, name: &str, texts: Vec<Option<String>>) {
        let name = self.named(name);
        self.push(Column::new(&name, ColumnKind::Text), texts_of(texts));
    }

    /// Adds a column of numbers without errors.
    pub(super) fn add_numbers(&mut self, name: &str, unit: &Unit, role: Role, numbers: &[Option<f64>]) {
        let name = self.named(name);
        self.push(Column::number(&name, unit.symbol()).role(role), numbers_of(numbers.iter().copied()));
    }

    /// Adds a column of numbers and one with the error of each.
    pub(super) fn add_measures(&mut self, name: &str, unit: &Unit, numbers: &[Option<RecipeMeasure>]) {
        let name = self.named(name);
        let error = self.named(&format!("{name} error"));
        let values = numbers_of(numbers.iter().map(|number| number.map(|number| number.value)));
        let errors = numbers_of(numbers.iter().map(|number| number.and_then(|number| number.error)));
        self.push(Column::number(&name, unit.symbol()), values);
        self.push(Column::number(&error, unit.symbol()).role(Role::ErrorOf(name)), errors);
    }

    /// The table of all of them.
    pub(super) fn table(self, conditions: Conditions) -> Result<HeldTable, DatasetError> {
        HeldTable::new(Columns::new(self.columns)?, conditions, self.cells)
    }
}

/// A cell each; one that is not known, or is no number, is missing and never 0.
fn numbers_of(numbers: impl Iterator<Item = Option<f64>>) -> Values {
    Values::Numbers(numbers.map(|number| number.filter(|number| number.is_finite()).unwrap_or(f64::NAN)).collect())
}

fn texts_of(texts: Vec<Option<String>>) -> Values {
    Values::Texts(texts.into_iter().map(|text| text.map(Arc::from)).collect())
}
