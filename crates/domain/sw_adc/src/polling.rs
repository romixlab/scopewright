//! One channel read again and again, its readings given as the values of an observed property.

use crate::tracks::Measured;
use std::sync::Arc;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp, decode};
use wire_weaver::call::{BoxFuture, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::observe::{ObserveEnd, ObserveMode, Observed};
use ww_adc::{AdcError, Prefix};
use ww_si::{Micros, Nanos};

/// How often a channel is read when neither the observer nor the host's settings name a rate.
pub const PERIOD: Micros<u32> = Micros::new(100_000);

/// The shortest time between two readings of a channel.
pub const PERIOD_MIN: Micros<u32> = Micros::new(1_000);

/// The clock that paces the readings.
pub trait Timer: Send + Sync {
    /// The time now, from any fixed start.
    fn now(&self) -> Nanos<i64>;

    /// A future that is ready once the time reaches `at`.
    fn sleep_until(&self, at: Nanos<i64>) -> BoxFuture<'static, ()>;
}

/// The mode a channel is observed in when `asked`, and the time between two readings: `usual` at least for an observer
/// that wants the changes. `None` for a mode a polled property does not have.
pub(crate) fn period(asked: ObserveMode, usual: Micros<u32>) -> Option<(ObserveMode, Micros<u32>)> {
    let every = match asked {
        ObserveMode::Periodic { every } => every.max(PERIOD_MIN),
        ObserveMode::OnChange { min } | ObserveMode::OnChangeOrBeat { min, .. } => min.max(usual).max(PERIOD_MIN),
        _ => return None,
    };
    Some((ObserveMode::Periodic { every }, every))
}

/// The call that reads one channel.
pub(crate) struct Reading {
    pub(crate) device: Arc<dyn ByPath>,
    pub(crate) cx: CallContext,
    /// The path of the converter's `read`.
    pub(crate) path: Vec<u32>,
    /// The channel, as `read` takes it.
    pub(crate) arguments: Vec<u8>,
    pub(crate) measured: Measured,
    /// The prefix of the channel's values.
    pub(crate) prefix: Prefix,
}

impl Reading {
    /// The channel's value now, as an update of its property. A converter that is busy or without power misses one
    /// value; an error ends the observation.
    async fn take(&self) -> Result<Observed, Error> {
        let answer = self.device.request(&self.cx, &self.path, PathOp::Call(self.arguments.clone())).await;
        let bytes = match answer.and_then(|answer| answer.into_bytes()) {
            Ok(bytes) => bytes,
            Err(error) => return missed(error),
        };
        let reading = decode::<Result<ww_adc::Reading, AdcError>>(&bytes)?;
        let reading = reading.map_err(|error| Error::internal(format!("the converter refused a channel it lists: {error:?}")))?;
        match self.measured.encoded(self.prefix, reading.value) {
            Some(value) => Ok(Observed::Value {
                index: self.measured.property(),
                t: Some(reading.t),
                value: value?,
            }),
            None => Ok(Observed::Missed { updates: 1 }),
        }
    }
}

/// What an observer is told of a reading that failed with `error`.
fn missed(error: Error) -> Result<Observed, Error> {
    match error.kind() {
        ErrorKind::Common | ErrorKind::Overloaded | ErrorKind::DeadlineExceeded => Ok(Observed::Missed { updates: 1 }),
        ErrorKind::Unavailable => Ok(Observed::Ended(ObserveEnd::DeviceGone)),
        _ => Err(error),
    }
}

/// A channel being polled.
pub(crate) struct Polling {
    reading: Reading,
    timer: Arc<dyn Timer>,
    period: Nanos<i64>,
    /// When the next reading is due; `None` before the first, which is taken at once.
    due: Option<Nanos<i64>>,
    /// The last update ended the observation.
    over: bool,
}

impl Polling {
    /// `reading` taken every `period` of `timer`.
    pub(crate) fn new(reading: Reading, timer: Arc<dyn Timer>, period: Micros<u32>) -> Self {
        let period = Nanos::new(i64::from(period.get()) * 1_000);
        Self { reading, timer, period, due: None, over: false }
    }

    /// The updates, each taken when it is asked for and due.
    pub(crate) fn updates(self) -> ItemStream<Observed> {
        item_stream(futures_lite::stream::unfold(self, Self::next))
    }

    async fn next(mut self) -> Option<(Result<Observed, Error>, Self)> {
        if self.over {
            return None;
        }
        if let Some(due) = self.due {
            self.timer.sleep_until(due).await;
        }
        let now = self.timer.now();
        self.due = Some(following(self.due.unwrap_or(now), self.period, now));
        let update = self.reading.take().await;
        self.over = matches!(update, Err(_) | Ok(Observed::Ended(_)));
        Some((update, self))
    }
}

/// When the reading after the one of `due` is taken, at `now`: on the grid of `period`, past what is over already.
fn following(due: Nanos<i64>, period: Nanos<i64>, now: Nanos<i64>) -> Nanos<i64> {
    let late = now.get().saturating_sub(due.get()).max(0);
    let periods = late.checked_div(period.get()).unwrap_or(0).saturating_add(1);
    Nanos::new(due.get().saturating_add(period.get().saturating_mul(periods)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_reading_skips_the_ones_it_missed() {
        let next = |due, now| following(Nanos::new(due), Nanos::new(100), Nanos::new(now)).get();
        assert_eq!(next(1_000, 1_000), 1_100, "on time");
        assert_eq!(next(1_000, 1_040), 1_100, "a little late: the grid stays");
        assert_eq!(next(1_000, 1_350), 1_400, "three periods late: no burst to catch up");
    }

    #[test]
    fn a_rate_is_kept_and_a_change_is_polled_for() {
        let every = |asked| period(asked, PERIOD).map(|(_, every)| every);
        let asked = Micros::new(20_000);
        assert_eq!(every(ObserveMode::Periodic { every: asked }), Some(asked));
        assert_eq!(every(ObserveMode::Periodic { every: Micros::new(0) }), Some(PERIOD_MIN));
        assert_eq!(every(ObserveMode::OnChange { min: Micros::new(0) }), Some(PERIOD));
        let usual = |usual| period(ObserveMode::OnChange { min: asked }, usual).map(|(_, every)| every);
        assert_eq!(usual(Micros::new(50_000)), Some(Micros::new(50_000)), "slower than the changes asked for");
        assert_eq!(usual(Micros::new(0)), Some(asked), "never faster than the observer takes");
        assert_eq!(
            period(ObserveMode::OnChange { min: Micros::new(0) }, Micros::new(0)).map(|(_, every)| every),
            Some(PERIOD_MIN)
        );
        assert_eq!(every(ObserveMode::Samples { every: asked, max_age: asked }), None, "no samples in between");
    }
}
