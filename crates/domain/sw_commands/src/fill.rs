//! When a session's store in RAM is expected to reach its limit (PLAT-39).
//!
//! The keeper samples how much the store took in, what it holds and what it dropped, at each look. [Fill] keeps the
//! samples of the last [WINDOW], one per [SAMPLE_GAP], and gives the rate over them once they span [SPAN_MIN];
//! [forecast] turns it into the time left until the store holds its limit, told only within the setting
//! `session.memory_warn`.

use std::collections::VecDeque;
use sw_api_types::SessionTime;
use sw_capture::Held;
use sw_settings::Bytes;
use ww_si::exact_units::Rounding;
use ww_si::exact_units::prefix::One;
use ww_si::units::Sample;
use ww_si::{Count, Nanos, Secs};

/// How far back the rate looks.
const WINDOW: Nanos<i64> = Nanos::new(30_000_000_000);
/// The least span of samples a rate is taken over: a burst shorter than this is no trend.
const SPAN_MIN: Nanos<i64> = Nanos::new(5_000_000_000);
/// The least time between two samples kept: a later one within it of the one before the last replaces the last.
const SAMPLE_GAP: Nanos<i64> = Nanos::new(500_000_000);
/// Most samples kept: [WINDOW] over [SAMPLE_GAP], and one more.
const SAMPLES_MAX: Count<Sample, u8> = Count::new(61);

/// The bytes a store took in, sampled over the last [WINDOW].
#[derive(Debug, Default)]
pub(crate) struct Fill {
    /// When, and the bytes it held and dropped together then; oldest first.
    samples: VecDeque<(SessionTime, Bytes)>,
}

impl Fill {
    /// Notes that the store took in `total` bytes by `at`. A total below the last one, as after a spill or a new
    /// store, starts the samples anew.
    pub(crate) fn add(&mut self, at: SessionTime, total: Bytes) {
        if self.samples.back().is_some_and(|(_, last)| *last > total) {
            self.samples.clear();
        }
        let since = |from: SessionTime| at.raw().saturating_sub(from.raw());
        // The last sample stands in until the next one lies a gap past the one before it.
        let before_last = self.samples.len().checked_sub(2).and_then(|at| self.samples.get(at));
        if before_last.is_some_and(|(before, _)| since(*before) < SAMPLE_GAP.get()) {
            self.samples.pop_back();
        }
        while self.samples.len() >= usize::from(SAMPLES_MAX.get())
            || self.samples.front().is_some_and(|(first, _)| since(*first) > WINDOW.get())
        {
            self.samples.pop_front();
        }
        self.samples.push_back((at, total));
    }

    /// The time until `room` more bytes are taken in at the rate of the samples; `None` while they span less than
    /// [SPAN_MIN] or the store takes nothing in.
    pub(crate) fn time_to(&self, room: Bytes) -> Option<Secs<u32>> {
        let (Some((first, from)), Some((last, to))) = (self.samples.front(), self.samples.back()) else {
            return None;
        };
        let span = last.raw().saturating_sub(first.raw());
        let taken = to.get().saturating_sub(from.get());
        if span < SPAN_MIN.get() || taken == 0 {
            return None;
        }
        // room / (taken / span), rounded up; a whole nanosecond up rounds up to the same second
        let wait = (u128::from(room.get()) * u128::from(span.unsigned_abs())).div_ceil(u128::from(taken));
        // past u64 nanoseconds, more than 500 years, is past u32 seconds too
        let wait = Nanos::<u64>::new(u64::try_from(wait).unwrap_or(u64::MAX));
        Some(wait.to_saturating::<One, u32>(Rounding::Ceil))
    }
}

/// When the store that `held` describes reaches `memory_max`, if within `warn`: `None` past it, for a `warn` of 0,
/// and once the store is full or drops. Rounded up to [STEP] seconds, so a reader is told of a change only as often.
pub(crate) fn forecast(fill: &Fill, held: &Held, memory_max: Bytes, warn: Secs<u32>) -> Option<Secs<u32>> {
    if warn.get() == 0 || held.full || held.dropped.get() > 0 {
        return None;
    }
    let room = Bytes::new(memory_max.get().saturating_sub(held.bytes.get()));
    let left = fill.time_to(room)?.get();
    (left <= warn.get()).then(|| Secs::new(left.div_ceil(STEP).saturating_mul(STEP)))
}

/// Seconds a forecast is rounded up to.
pub(crate) const STEP: u32 = 5;

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn at(secs: f64) -> SessionTime {
        SessionTime::new(Nanos::new((secs * 1e9) as i64))
    }

    fn held(bytes: u64) -> Held {
        Held { bytes: Bytes::new(bytes), dropped: Bytes::new(0), full: false }
    }

    /// A store filled at 1 MiB a second for `secs` seconds, sampled every 200 ms.
    fn filled(secs: u32) -> Fill {
        let mut fill = Fill::default();
        for step in 0..=secs * 5 {
            fill.add(at(f64::from(step) * 0.2), Bytes::new(u64::from(step) * MIB / 5));
        }
        fill
    }

    #[test]
    fn a_steady_fill_forecasts_the_time_to_the_limit() {
        let fill = filled(20);
        assert_eq!(fill.time_to(Bytes::new(120 * MIB)).map(Secs::get), Some(120));
        let forecast = forecast(&fill, &held(20 * MIB), Bytes::new(140 * MIB), Secs::new(300));
        assert_eq!(forecast.map(Secs::get), Some(120), "within 5 minutes: told");
        let far = super::forecast(&fill, &held(20 * MIB), Bytes::new(1000 * MIB), Secs::new(300));
        assert_eq!(far, None, "980 s away: past 5 minutes, not told");
    }

    #[test]
    fn a_forecast_needs_a_span_a_rate_and_a_warning_time() {
        assert_eq!(filled(3).time_to(Bytes::new(MIB)), None, "3 s of samples are no trend");
        let mut idle = Fill::default();
        for step in 0..100 {
            idle.add(at(f64::from(step) * 0.2), Bytes::new(MIB));
        }
        assert_eq!(idle.time_to(Bytes::new(MIB)), None, "a store that takes nothing in never fills");
        let fill = filled(20);
        assert_eq!(
            forecast(&fill, &held(0), Bytes::new(10 * MIB), Secs::new(0)),
            None,
            "a warning time of 0 never warns"
        );
        let dropping = Held { dropped: Bytes::new(MIB), ..held(0) };
        assert_eq!(forecast(&fill, &dropping, Bytes::new(10 * MIB), Secs::new(300)), None, "it drops already");
    }

    #[test]
    fn the_rate_follows_the_last_thirty_seconds_and_a_fall_starts_anew() {
        let mut fill = Fill::default();
        // a minute at 10 MiB/s, then 10 s at 1 MiB/s
        for step in 0..=300_u32 {
            fill.add(at(f64::from(step) * 0.2), Bytes::new(u64::from(step) * 2 * MIB));
        }
        for step in 1..=50_u32 {
            fill.add(at(60.0 + f64::from(step) * 0.2), Bytes::new(600 * MIB + u64::from(step) * MIB / 5));
        }
        let left = fill.time_to(Bytes::new(100 * MIB)).map(Secs::get).expect("a rate");
        assert!((15..=40).contains(&left), "the old rate fades out of the window: {left} s");
        assert!(fill.samples.len() <= usize::from(SAMPLES_MAX.get()), "{}", fill.samples.len());
        fill.add(at(71.0), Bytes::new(MIB));
        assert_eq!(fill.samples.len(), 1, "a spill or a new store starts the samples anew");
    }

    #[test]
    fn a_forecast_rounds_up_to_its_step() {
        let fill = filled(20);
        let forecast = forecast(&fill, &held(0), Bytes::new(121 * MIB), Secs::new(300)).map(Secs::get);
        assert_eq!(forecast, Some(125));
    }
}
