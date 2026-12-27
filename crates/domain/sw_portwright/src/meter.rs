//! The power meter: the readings of the last seconds, the totals, and how a value is averaged and marked.

use core::ops::RangeInclusive;
use portwright_api::{MeterDeadband, MeterReading, MeterTotals};
use std::collections::VecDeque;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::units::Sample;
use ww_si::{Ampere, Count, Micros, Millis, Second, Volt, Watt};

/// How far back [Trace] reaches.
pub const TRACE: Millis<u32> = Millis::new(8_000);
/// The samples of a lane: one per 50 ms, the shortest time between two readings.
pub const TRACE_SAMPLES: Count<Sample, u16> = Count::new(160);
/// How much older than the newest reading one may be and still belongs to the same run of the device. The samples of a
/// batch come up to 0.1 s after a single value taken later; a device that restarted needs longer than this to be found.
const LATE_MAX: Millis<u32> = Millis::new(1_000);
/// Most readings whose power is kept: as many as a panel takes changes in one frame, so it misses none between two.
const POWERS_MAX: Count<Sample, u16> = Count::new(1_024);
/// The shortest and the longest time between two readings.
const READING_TIMES: (Millis<u32>, Millis<u32>) = (Millis::new(50), Millis::new(500));

/// What the meter last said.
#[derive(Debug, Clone, Default)]
pub struct Meter {
    /// Voltage and current now.
    pub reading: Option<MeterReading>,
    /// Charge, energy and peak since the last reset.
    pub totals: Option<MeterTotals>,
    /// Over how long one value is averaged.
    pub window: Option<Second>,
    /// How far a value moves before it is marked on the timeline.
    pub deadband: Option<MeterDeadband>,
    /// The readings of the last [TRACE].
    pub trace: Trace,
    powers: Powers,
}

impl Model for Meter {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new()
            .follow_beating("meter", &["reading", "totals"], READING_TIMES)
            .read("meter.window")
            .read("meter.deadband"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "meter.reading" => {
                let reading: MeterReading = value.read()?;
                self.trace.push(value.at, &reading);
                if self.powers.push(value.at, power(&reading)) {
                    self.reading = Some(reading);
                }
            }
            "meter.totals" => self.totals = Some(value.read()?),
            "meter.window" => self.window = Some(value.read()?),
            "meter.deadband" => self.deadband = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}

impl Meter {
    /// The power now: VBUS in times the current.
    pub fn power(&self) -> Option<Watt> {
        self.reading.as_ref().map(power)
    }

    /// The power of each reading after the one the device took at `last`, oldest first and with its time on the device's
    /// clock: what a panel has not put on its lane yet. All that are kept without a `last`, and after a restart of the
    /// device. A reading without a time has no place on a lane and is not among them.
    pub fn powers_after(&self, last: Option<Second>) -> impl Iterator<Item = (Second, Watt)> {
        self.powers.after(last)
    }
}

/// Whether a device whose clock said `before` started again before it said `now`.
fn is_restart(before: Second, now: Second) -> bool {
    before.to_f64() - now.to_f64() > Second::from(LATE_MAX).to_f64()
}

/// The power of the last readings, each at its time on the device's clock, by time.
#[derive(Debug, Clone, Default)]
struct Powers(VecDeque<(Second, Watt)>);

impl Powers {
    /// Adds `power`, of a reading taken at `at`; whether that reading is the newest. One without a time is, and is not kept.
    ///
    /// A single value and the samples of a batch come in no fixed order, so a late one goes to its place. One more than
    /// [LATE_MAX] older starts anew: the device restarted.
    fn push(&mut self, at: Option<Second>, power: Watt) -> bool {
        let Some(at) = at else { return true };
        if self.0.back().is_some_and(|&(newest, _)| is_restart(newest, at)) {
            self.0.clear();
        }
        let place = self.until(at);
        let is_newest = place == self.0.len();
        self.0.insert(place, (at, power));
        if self.0.len() > usize::from(POWERS_MAX.get()) {
            self.0.pop_front();
        }
        is_newest
    }

    /// Those after `last`; all of them without one, and where the device restarted since.
    fn after(&self, last: Option<Second>) -> impl Iterator<Item = (Second, Watt)> {
        let newest = self.0.back().map(|&(at, _)| at);
        let is_same_run = |last: &Second| newest.is_some_and(|newest| !is_restart(*last, newest));
        let from = last.filter(is_same_run).map_or(0, |last| self.until(last));
        self.0.range(from..).copied()
    }

    /// How many were taken at `at` or before.
    fn until(&self, at: Second) -> usize {
        self.0.partition_point(|(taken, _)| taken.to_f64() <= at.to_f64())
    }
}

/// [TRACE] on the scale of the readings' times.
fn trace() -> Second {
    Second::from(TRACE)
}

/// The step of a lane `at` lies in, counted from the start of the device's clock.
fn step_of(at: Second) -> i64 {
    (at.to_f64() * f64::from(TRACE_SAMPLES.get()) / trace().to_f64()).floor() as i64
}

/// VBUS in times the current of `reading`.
fn power(reading: &MeterReading) -> Watt {
    Watt::base((reading.vbus_in.to_f64() * reading.current.to_f64()) as f32)
}

/// One reading at its time on the device's clock.
#[derive(Debug, Clone)]
struct Point {
    at: Second,
    current: Ampere,
    vbus_in: Volt,
}

/// The readings of the last [TRACE], by the device's clock.
#[derive(Debug, Clone, Default)]
pub struct Trace {
    points: VecDeque<Point>,
}

impl Trace {
    /// Adds `reading`, taken at `at`; whether it is the newest. One without a time is, and is not drawn.
    ///
    /// The device sends every sample while a recording or a level wants them, 1 600 a second: of those in one step of
    /// the lane the last is kept. A single value and the samples of a batch come in no fixed order, so a late one goes
    /// to its place. One more than [LATE_MAX] older starts the trace anew: the device restarted.
    fn push(&mut self, at: Option<Second>, reading: &MeterReading) -> bool {
        let Some(at) = at else { return true };
        let time = at.to_f64();
        let newest = self.points.back().map(|last| last.at.to_f64());
        if newest.is_some_and(|newest| newest - time > Second::from(LATE_MAX).to_f64()) {
            self.points.clear();
        }
        let is_newest = self.points.back().is_none_or(|last| last.at.to_f64() <= time);
        let point = Point { at, current: reading.current, vbus_in: reading.vbus_in };
        let place = self.points.partition_point(|point| point.at.to_f64() <= time);
        let is_in_step = |point: &Point| step_of(point.at) == step_of(at);
        if place > 0 && is_in_step(&self.points[place - 1]) {
            self.points[place - 1] = point;
        } else if self.points.get(place).is_none_or(|next| !is_in_step(next)) {
            self.points.insert(place, point);
        }
        // The point before the span stays: its value holds until the first one inside.
        let from = self.points.back().map_or(time, |last| last.at.to_f64()) - trace().to_f64();
        while self.points.get(1).is_some_and(|second| second.at.to_f64() <= from) {
            self.points.pop_front();
        }
        is_newest
    }

    /// The current in amperes, oldest first and one per [TRACE_SAMPLES] of the span; empty before the first reading.
    /// The part of the span before it is NaN: nothing was measured.
    pub fn current(&self) -> Vec<f32> {
        self.sampled(|point| point.current.to_f64())
    }

    /// VBUS in volts, as [Self::current].
    pub fn vbus_in(&self) -> Vec<f32> {
        self.sampled(|point| point.vbus_in.to_f64())
    }

    /// The power in watts, as [Self::current].
    pub fn power(&self) -> Vec<f32> {
        self.sampled(|point| point.vbus_in.to_f64() * point.current.to_f64())
    }

    /// `of` each sample of the span that ends at the last reading; a value holds until the next one, and before the
    /// first reading there is none.
    fn sampled(&self, of: impl Fn(&Point) -> f64) -> Vec<f32> {
        let Some(last) = self.points.back() else { return Vec::new() };
        let from = last.at.to_f64() - trace().to_f64();
        let samples = TRACE_SAMPLES.get();
        let step = trace().to_f64() / f64::from(samples);
        let mut points = self.points.iter().peekable();
        let mut held = f64::NAN;
        let sample = |k: u16| {
            let until = from + step * f64::from(k + 1);
            // half a step more, so the last reading is in the last sample however the sum rounds
            while let Some(point) = points.next_if(|point| point.at.to_f64() <= until + step / 2.0) {
                held = of(point);
            }
            held as f32
        };
        (0..samples).map(sample).collect()
    }
}

/// The averaging windows the meter takes.
pub const WINDOWS: RangeInclusive<Micros<u32>> = Micros::new(700)..=Micros::new(14_900);

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(amps: f32) -> MeterReading {
        MeterReading { vbus_in: Volt::base(5.0), current: Ampere::base(amps) }
    }

    fn told(at: f32, amps: f32) -> Value {
        Value::of("meter.reading", Some(Second::base(at)), &reading(amps)).expect("a reading")
    }

    #[test]
    fn a_reading_is_shown_and_drawn() {
        let mut meter = Meter::default();
        meter.take(&told(10.0, 0.1)).expect("a reading");
        meter.take(&told(11.0, 0.2)).expect("a reading");
        assert_eq!(meter.reading, Some(reading(0.2)));
        assert!((meter.power().expect("a power").to_f64() - 1.0).abs() < 1e-6);
        let trace = meter.trace.current();
        assert_eq!(trace.len(), usize::from(TRACE_SAMPLES.get()));
        assert!(trace[0].is_nan(), "nothing was measured then");
        assert!(trace.ends_with(&[0.1, 0.2]));
    }

    #[test]
    fn the_trace_holds_the_last_seconds_and_starts_anew_with_the_device() {
        let mut meter = Meter::default();
        for second in 0..100_u8 {
            meter.take(&told(f32::from(second), f32::from(second))).expect("a reading");
        }
        assert_eq!(meter.trace.current()[0], 91.0);
        assert!(meter.trace.points.len() <= 9);
        meter.take(&told(0.5, 3.0)).expect("a reading");
        assert_eq!(meter.trace.points.len(), 1);
    }

    #[test]
    fn a_late_reading_goes_to_its_place() {
        let mut meter = Meter::default();
        for (at, amps) in [(20.0, 0.1), (21.0, 0.2), (20.5, 0.9), (22.0, 0.3)] {
            meter.take(&told(at, amps)).expect("a reading");
            assert!(meter.reading != Some(reading(0.9)), "the newest is shown");
        }
        let times: Vec<_> = meter.trace.points.iter().map(|point| point.at.to_f64()).collect();
        assert_eq!(times, [20.0, 20.5, 21.0, 22.0]);
    }

    #[test]
    fn every_sample_of_the_meter_leaves_the_whole_span() {
        let mut meter = Meter::default();
        // 1 600 a second for 10 s
        for sample in 0..16_000_u16 {
            let at = f32::from(sample) / 1_600.0;
            meter.take(&told(at, at)).expect("a reading");
        }
        let trace = meter.trace.current();
        assert!((1.9..2.2).contains(&trace[0]), "8 s back: {}", trace[0]);
        assert!(meter.trace.points.len() <= usize::from(TRACE_SAMPLES.get()) + 2);
    }

    /// The times of what [Meter::powers_after] gives.
    fn times(meter: &Meter, last: Option<f32>) -> Vec<f64> {
        meter.powers_after(last.map(Second::base)).map(|(at, _)| at.to_f64()).collect()
    }

    #[test]
    fn the_power_of_each_reading_is_told_once_at_its_time() {
        let mut meter = Meter::default();
        meter.take(&told(10.0, 0.1)).expect("a reading");
        meter.take(&told(11.0, -0.2)).expect("a reading");
        let powers: Vec<_> = meter.powers_after(None).map(|(at, power)| (at.to_f64(), power.to_f64())).collect();
        assert_eq!(powers.len(), 2);
        assert!((powers[0].1 - 0.5).abs() < 1e-6, "{powers:?}");
        assert!((powers[1].1 + 1.0).abs() < 1e-6, "what flows back is negative: {powers:?}");
        assert_eq!(times(&meter, Some(10.0)), [11.0]);
        assert_eq!(times(&meter, Some(11.0)), [0.0; 0], "nothing is told twice");
        assert_eq!(meter.power(), Some(power(&reading(-0.2))));
    }

    #[test]
    fn after_a_restart_only_the_new_powers_are_told() {
        let mut meter = Meter::default();
        meter.take(&told(100.0, 0.1)).expect("a reading");
        meter.take(&told(0.5, 0.3)).expect("a reading");
        assert_eq!(meter.reading, Some(reading(0.3)), "the newest is the one after the restart");
        assert_eq!(times(&meter, Some(100.0)), [0.5]);
        assert_eq!(times(&meter, None), [0.5]);
    }

    #[test]
    fn a_late_power_goes_to_its_place_and_does_not_show_as_the_newest() {
        let mut meter = Meter::default();
        for (at, amps) in [(20.0, 0.1), (21.0, 0.2), (20.5, 0.9), (22.0, 0.3)] {
            meter.take(&told(at, amps)).expect("a reading");
            assert_ne!(meter.reading, Some(reading(0.9)), "the newest is shown");
        }
        assert_eq!(times(&meter, None), [20.0, 20.5, 21.0, 22.0]);
    }

    #[test]
    fn a_reading_without_a_time_is_shown_and_has_no_place_on_a_lane() {
        let mut meter = Meter::default();
        let untimed = Value::of("meter.reading", None, &reading(0.4)).expect("a reading");
        meter.take(&untimed).expect("a reading");
        assert_eq!(meter.reading, Some(reading(0.4)));
        assert_eq!(times(&meter, None), [0.0; 0]);
    }

    #[test]
    fn a_model_nobody_asks_for_powers_keeps_only_the_last_ones() {
        let mut meter = Meter::default();
        for step in 0..2_000_u16 {
            meter.take(&told(f32::from(step), 0.1)).expect("a reading");
        }
        let kept = times(&meter, None);
        assert_eq!(kept.len(), usize::from(POWERS_MAX.get()));
        assert_eq!(kept.last(), Some(&1_999.0));
    }

    #[test]
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of("meter.reading", None, &7_u8).expect("a byte");
        assert!(Meter::default().take(&wrong).is_err());
    }
}
