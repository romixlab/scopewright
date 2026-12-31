//! The one clock of the file: that of the session.

use eventfull_export_module::Times;
use eventfull_export_module::api::{Clock, LossKind, LossOwned, Place};
use eventfull_export_module::losses;
use ww_si::{Nanos, Rounding, Secs, prefix};

/// Ticks of the track as the times of messages.
#[derive(Debug, Clone, Copy)]
pub(super) struct LogTimes {
    times: Times,
    /// Messages whose time the file cannot tell, as it lies before its zero.
    moved: u64,
}

impl LogTimes {
    pub(super) fn of(clock: &Clock) -> Self {
        Self { times: Times::of(*clock), moved: 0 }
    }

    /// Nanoseconds from the zero of the file to `tick`, which may lie before it.
    pub(super) fn signed(&self, tick: i64) -> Option<i64> {
        if self.times.has_date() {
            self.times.since_epoch(tick)
        } else {
            self.times.since_start(tick)
        }
    }

    /// The time of a message at `tick`. One before the zero of the file is moved there and counted.
    pub(super) fn at(&mut self, tick: i64) -> Nanos<u64> {
        let at = self.signed(tick);
        self.whole(at)
    }

    /// `at` as the time of a message.
    pub(super) fn whole(&mut self, at: Option<i64>) -> Nanos<u64> {
        let at = at.and_then(|at| u64::try_from(at).ok());
        if at.is_none() {
            self.moved += 1;
        }
        Nanos::new(at.unwrap_or(0))
    }

    /// The time from tick `from` to tick `to`.
    pub(super) fn between(&self, from: i64, to: i64) -> Option<Secs<f64>> {
        Nanos::new(self.times.between(from, to)?).to_rounded::<prefix::One, f64>(Rounding::NearestEven)
    }

    /// What the clock alone says is not kept.
    pub(super) fn losses(&self) -> Vec<LossOwned> {
        let place = Place::Track(0);
        let mut told = Vec::new();
        if !self.times.has_date() {
            told.push(LossOwned {
                place,
                kind: LossKind::NotHeld,
                text: "The clock has no date. Times are counted from the start of the export, and a viewer shows them as 1970.".to_owned(),
            });
        }
        if !self.times.is_exact() {
            told.push(losses::time_rounded(place));
        }
        told
    }

    /// What only the data showed.
    pub(super) fn end(&self) -> Vec<LossOwned> {
        let text = format!("Messages before the zero of the file's clock are moved to it: {}.", self.moved);
        let moved = (self.moved > 0).then(|| LossOwned { place: Place::Track(0), kind: LossKind::Rounded, text });
        moved.into_iter().collect()
    }
}
