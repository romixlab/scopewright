//! What was measured of each burst, as the rows of a table.

use super::spans::Span;
use eventfull_step_module::tables::CellsOwned;
use eventfull_step_module::{Result, too_large};
use sw_burst_maths::{Measured, NoDecay, SHAPE_PARTS, Term, Terms, measure};

/// Why a burst without a number for each of its rows is not measured.
const MISSING: &str = "has missing values";
/// Why one without rows is not.
const NO_ROWS: &str = "no rows of the curve in it";

/// A burst and what it is.
pub(super) struct Found {
    start: f64,
    end: f64,
    spacing: Option<f64>,
    has_rows: bool,
    /// The distance from a place to the next.
    pub(super) step: f64,
    /// None where there is no number for each row.
    pub(super) measured: Option<Measured>,
}

impl Found {
    /// Measures the burst at `span` of the values `y`, which lie `step` apart.
    pub(super) fn of(span: &Span, y: &[f64], (step, terms): (f64, Terms)) -> Self {
        let samples = y.get(span.samples.clone()).unwrap_or_default();
        let quiet: Vec<f64> = y.get(span.quiet.clone()).unwrap_or_default().iter().copied().filter(|y| y.is_finite()).collect();
        Self {
            start: span.start,
            end: span.end,
            spacing: span.spacing,
            has_rows: !samples.is_empty(),
            step,
            measured: measure(&quiet, samples, terms),
        }
    }

    /// Why it has no decay; None where it has one.
    pub(super) fn why(&self) -> Option<&'static str> {
        match &self.measured {
            Some(measured) => measured.decay.err().map(NoDecay::words),
            None if self.has_rows => Some(MISSING),
            None => Some(NO_ROWS),
        }
    }

    /// The numbers of its row, NaN where there is none.
    fn numbers(&self, has_shape: bool) -> Vec<f64> {
        let step = self.step;
        let decay = self.measured.as_ref().and_then(|measured| measured.decay.ok());
        let term = |term: Option<Term>| [term.map(|term| term.tau * step), term.map(|term| term.tau_error * step)];
        let [tau, tau_error] = term(decay.map(|decay| decay.first));
        let [second, second_error] = term(decay.and_then(|decay| decay.second));
        let of = |number: fn(&Measured) -> Option<f64>| self.measured.as_ref().and_then(number);
        let mut row = vec![
            Some(self.start),
            Some(self.end),
            Some(self.end - self.start),
            of(|measured| Some(measured.peak)),
            of(|measured| Some(measured.squares)).map(|squares| squares * step),
            tau,
            tau_error,
            second,
            second_error,
            of(|measured| measured.ring).map(|ring| ring / step),
            decay.map(|decay| decay.quality),
            self.spacing,
        ];
        if has_shape {
            let shape = self.measured.as_ref().and_then(|measured| measured.shape);
            row.extend((0..SHAPE_PARTS).map(|part| shape.and_then(|shape| shape.get(part).copied())));
        }
        row.into_iter()
            .map(|number| number.filter(|number| number.is_finite()).unwrap_or(f64::NAN))
            .collect()
    }
}

/// The cells of the table, a row for each burst.
pub(super) fn cells(found: &[Found], has_shape: bool) -> Result<Vec<CellsOwned>> {
    let mut columns = vec![Vec::with_capacity(found.len()); if has_shape { 12 + SHAPE_PARTS } else { 12 }];
    for burst in found {
        for (column, number) in columns.iter_mut().zip(burst.numbers(has_shape)) {
            column.push(number);
        }
    }
    let why = CellsOwned::texts(found.iter().map(Found::why));
    let why = why.ok_or_else(|| too_large("The reasons of so many bursts are too long for a table."))?;
    Ok(columns.into_iter().map(CellsOwned::numbers).chain([why]).collect())
}
