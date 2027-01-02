//! Where an operator's result shows on the timeline: over one span while it grows, then over what its input's run covers.

use eventfull_core::{ClockSpan, FactRef, RunId, TrackId};
use eventfull_store::{Aborted, Store, StoreError};

/// The puts that show a result's track.
#[derive(Debug)]
pub(crate) struct Shown {
    /// The span of the timeline [Self::show] shows it over; `None`: all of it.
    range: Option<ClockSpan>,
    /// None before [Self::show].
    puts: Vec<FactRef>,
}

impl Shown {
    /// A result that shows nowhere yet and will over `range`, or over all of the timeline when `None`.
    pub(crate) const fn new(range: Option<ClockSpan>) -> Self {
        Self { range, puts: Vec::new() }
    }

    /// Shows `track` of result run `run` over its range; one that shows already stays as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses the put.
    pub(crate) fn show(&mut self, store: &Store, (run, track): (RunId, TrackId)) -> Result<(), StoreError> {
        if self.puts.is_empty() {
            self.puts.push(store.put(run, &[track], self.range, Aborted::Refuse)?);
        }
        Ok(())
    }

    /// Shows `track` of result run `run` over `ranges` alone, in place of where it shows now; none leaves it as it is.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store refuses a put.
    pub(crate) fn show_over(&mut self, store: &Store, (run, track): (RunId, TrackId), ranges: &[ClockSpan]) -> Result<(), StoreError> {
        if ranges.is_empty() {
            return Ok(());
        }
        let puts = ranges.iter().map(|range| store.put(run, &[track], Some(*range), Aborted::Refuse));
        let puts = puts.collect::<Result<Vec<_>, _>>()?;
        for put in core::mem::replace(&mut self.puts, puts) {
            store.withdraw(put, &[track])?;
        }
        Ok(())
    }
}
