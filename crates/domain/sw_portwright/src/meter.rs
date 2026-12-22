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
/// Most readings kept: a dongle that sends more often than it was asked to loses the oldest.
const READINGS_MAX: usize = 1_024;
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
                self.reading = Some(reading);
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
}

/// [TRACE] on the scale of the readings' times.
fn trace() -> Second {
    Second::from(TRACE)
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
    /// Adds `reading`, taken at `at`; one without a time is not drawn. A time before the last one starts anew: the
    /// device restarted.
    fn push(&mut self, at: Option<Second>, reading: &MeterReading) {
        let Some(at) = at else { return };
        if self.points.back().is_some_and(|last| at.to_f64() < last.at.to_f64()) {
            self.points.clear();
        }
        self.points.push_back(Point { at, current: reading.current, vbus_in: reading.vbus_in });
        // The point before the span stays: its value holds until the first one inside.
        let from = at.to_f64() - trace().to_f64();
        while self.points.len() > READINGS_MAX || self.points.get(1).is_some_and(|second| second.at.to_f64() <= from) {
            self.points.pop_front();
        }
    }

    /// The current in amperes, oldest first and one per [TRACE_SAMPLES] of the span; empty before the first reading.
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
    /// first reading it is zero.
    fn sampled(&self, of: impl Fn(&Point) -> f64) -> Vec<f32> {
        let Some(last) = self.points.back() else { return Vec::new() };
        let from = last.at.to_f64() - trace().to_f64();
        let samples = TRACE_SAMPLES.get();
        let step = trace().to_f64() / f64::from(samples);
        let mut points = self.points.iter().peekable();
        let mut held = 0.0;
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
        assert_eq!(trace[0], 0.0);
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
    fn a_value_of_another_type_is_an_error() {
        let wrong = Value::of("meter.reading", None, &7_u8).expect("a byte");
        assert!(Meter::default().take(&wrong).is_err());
    }
}
