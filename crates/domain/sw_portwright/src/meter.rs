//! The power meter: the newest reading, the range of the last seconds, the totals, and how a value is averaged and marked.

use core::ops::RangeInclusive;
use portwright_api::{MeterDeadband, MeterReading, MeterTotals};
use std::collections::VecDeque;
use std::sync::Arc;
use sw_tree::live::{Model, Plan};
use sw_tree::typed::{Device, Value};
use wire_weaver::call::Error;
use ww_si::units::Sample;
use ww_si::{Ampere, Count, Micros, Millis, Second, Watt};

/// The steps of [Spans], and how long each is: 8 s in all, none shorter than the longest time between two readings.
const STEPS: i64 = 16;
const STEP: Millis<u32> = Millis::new(500);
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
    spans: Spans,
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
                self.spans.push(value.at, &reading);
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

    /// The lowest and the highest current of the last 8 s, by the device's clock; `None` before the first reading.
    pub fn current_span(&self) -> Option<(Ampere, Ampere)> {
        self.spans.of(|step| step.current, Ampere::to_f64)
    }

    /// The lowest and the highest power, as [Self::current_span].
    pub fn power_span(&self) -> Option<(Watt, Watt)> {
        self.spans.of(|step| step.power, Watt::to_f64)
    }

    /// The power of each reading after `last`, oldest first: what a panel has not put on its lane yet. All that are kept
    /// without a `last`, and when the model started anew since or the device did. A reading without a time has no place on
    /// a lane and is not among them.
    pub fn powers_after(&self, last: Option<&Taken>) -> impl Iterator<Item = (Taken, Watt)> {
        self.powers.after(last)
    }
}

/// When the device took a reading.
#[derive(Debug, Clone)]
pub struct Taken {
    /// On the device's clock.
    pub at: Second,
    /// The run of readings it belongs to: a device that started again tells the same times once more, however soon.
    run: Arc<()>,
}

/// Whether a device whose clock said `before` started again before it said `now`.
fn is_restart(before: Second, now: Second) -> bool {
    before.to_f64() - now.to_f64() > Second::from(LATE_MAX).to_f64()
}

/// The power of the last readings of one run, each at its time on the device's clock, by time.
#[derive(Debug, Clone, Default)]
struct Powers {
    run: Arc<()>,
    kept: VecDeque<(Second, Watt)>,
}

impl Powers {
    /// Adds `power`, of a reading taken at `at`; whether that reading is the newest. One without a time is, and is not kept.
    ///
    /// A single value and the samples of a batch come in no fixed order, so a late one goes to its place. One more than
    /// [LATE_MAX] older starts anew: the device restarted.
    fn push(&mut self, at: Option<Second>, power: Watt) -> bool {
        let Some(at) = at else { return true };
        if self.kept.back().is_some_and(|&(newest, _)| is_restart(newest, at)) {
            *self = Self::default();
        }
        let place = self.until(at);
        let is_newest = place == self.kept.len();
        self.kept.insert(place, (at, power));
        if self.kept.len() > usize::from(POWERS_MAX.get()) {
            self.kept.pop_front();
        }
        is_newest
    }

    /// Those after `last`; all of them without one, and where it belongs to another run.
    fn after(&self, last: Option<&Taken>) -> impl Iterator<Item = (Taken, Watt)> {
        let last = last.filter(|last| Arc::ptr_eq(&last.run, &self.run));
        let from = last.map_or(0, |last| self.until(last.at));
        let taken = |at| Taken { at, run: Arc::clone(&self.run) };
        self.kept.range(from..).map(move |&(at, power)| (taken(at), power))
    }

    /// How many were taken at `at` or before.
    fn until(&self, at: Second) -> usize {
        self.kept.partition_point(|(taken, _)| taken.to_f64() <= at.to_f64())
    }
}

/// VBUS in times the current of `reading`.
fn power(reading: &MeterReading) -> Watt {
    Watt::base((reading.vbus_in.to_f64() * reading.current.to_f64()) as f32)
}

/// The lowest and the highest of the readings in one [STEP] of the device's clock.
#[derive(Debug, Clone)]
struct Step {
    /// Which step it is, counted from the start of that clock.
    number: i64,
    /// When the last reading in it was taken.
    last: Second,
    current: (Ampere, Ampere),
    power: (Watt, Watt),
}

/// The ranges of the last [STEPS], by time. They stay as few while the device sends every sample, 1 600 a second.
#[derive(Debug, Clone, Default)]
struct Spans(VecDeque<Step>);

impl Spans {
    /// Adds `reading`, taken at `at`; one without a time has no step. A restart of the device starts anew.
    fn push(&mut self, at: Option<Second>, reading: &MeterReading) {
        let Some(at) = at else { return };
        if self.0.back().is_some_and(|newest| is_restart(newest.last, at)) {
            self.0.clear();
        }
        let number = (at.to_f64() / Second::from(STEP).to_f64()).floor() as i64;
        let (current, power) = (reading.current, power(reading));
        let place = self.0.partition_point(|step| step.number < number);
        match self.0.get_mut(place) {
            Some(step) if step.number == number => {
                step.current = widened(step.current, current, Ampere::to_f64);
                step.power = widened(step.power, power, Watt::to_f64);
                if step.last.to_f64() < at.to_f64() {
                    step.last = at;
                }
            }
            _ => self.0.insert(
                place,
                Step {
                    number,
                    last: at,
                    current: (current, current),
                    power: (power, power),
                },
            ),
        }
        let oldest = self.0.back().map_or(number, |newest| newest.number) - STEPS;
        while self.0.front().is_some_and(|step| step.number <= oldest) {
            self.0.pop_front();
        }
    }

    /// The lowest and the highest of what `range` takes out of each step.
    fn of<T: Copy>(&self, range: impl Fn(&Step) -> (T, T), number: impl Fn(&T) -> f64 + Copy) -> Option<(T, T)> {
        let ranges = self.0.iter().map(range);
        ranges.reduce(|all, (lowest, highest)| widened(widened(all, lowest, number), highest, number))
    }
}

/// The range from `lowest` to `highest` widened to hold `value`, compared by `number`.
fn widened<T: Copy>((lowest, highest): (T, T), value: T, number: impl Fn(&T) -> f64) -> (T, T) {
    let at = number(&value);
    (
        if at < number(&lowest) { value } else { lowest },
        if at > number(&highest) { value } else { highest },
    )
}

/// The averaging windows the meter takes.
pub const WINDOWS: RangeInclusive<Micros<u32>> = Micros::new(700)..=Micros::new(14_900);

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Volt;

    fn reading(amps: f32) -> MeterReading {
        MeterReading { vbus_in: Volt::base(5.0), current: Ampere::base(amps) }
    }

    fn told(at: f32, amps: f32) -> Value {
        Value::of("meter.reading", Some(Second::base(at)), &reading(amps)).expect("a reading")
    }

    #[test]
    fn the_newest_reading_is_shown() {
        let mut meter = Meter::default();
        meter.take(&told(10.0, 0.1)).expect("a reading");
        meter.take(&told(11.0, 0.2)).expect("a reading");
        assert_eq!(meter.reading, Some(reading(0.2)));
        assert!((meter.power().expect("a power").to_f64() - 1.0).abs() < 1e-6);
    }

    /// The lowest and the highest current of the last seconds, in amperes.
    fn currents(meter: &Meter) -> Option<(f64, f64)> {
        meter.current_span().map(|(lowest, highest)| (lowest.to_f64(), highest.to_f64()))
    }

    #[test]
    fn the_range_is_of_the_last_seconds_and_starts_anew_with_the_device() {
        let mut meter = Meter::default();
        assert_eq!(currents(&meter), None, "no zero stands for what was not measured");
        for second in 0..100_u8 {
            meter.take(&told(f32::from(second), f32::from(second))).expect("a reading");
        }
        assert_eq!(currents(&meter), Some((92.0, 99.0)));
        meter.take(&told(0.5, -3.0)).expect("a reading");
        assert_eq!(currents(&meter), Some((-3.0, -3.0)));
        let watts = meter.power_span().map(|(lowest, highest)| (lowest.to_f64(), highest.to_f64()));
        assert_eq!(watts, Some((-15.0, -15.0)));
    }

    #[test]
    fn a_late_reading_is_in_the_range() {
        let mut meter = Meter::default();
        for (at, amps) in [(20.0, 0.25), (21.0, 0.5), (20.5, 2.0), (22.0, 0.25)] {
            meter.take(&told(at, amps)).expect("a reading");
        }
        assert_eq!(currents(&meter), Some((0.25, 2.0)));
    }

    #[test]
    fn every_sample_of_the_meter_leaves_the_range_of_the_whole_span() {
        let mut meter = Meter::default();
        // 1 600 a second for 10 s
        for sample in 0..16_000_u16 {
            let at = f32::from(sample) / 1_600.0;
            meter.take(&told(at, at)).expect("a reading");
        }
        let (lowest, highest) = currents(&meter).expect("a range");
        assert!((1.9..2.6).contains(&lowest), "8 s back: {lowest}");
        assert!(highest > 9.9, "{highest}");
        assert!(meter.spans.0.len() <= 16);
    }

    /// The times of what [Meter::powers_after] gives.
    fn times(meter: &Meter, last: Option<&Taken>) -> Vec<f64> {
        meter.powers_after(last).map(|(taken, _)| taken.at.to_f64()).collect()
    }

    /// The newest reading that is told.
    fn newest(meter: &Meter) -> Taken {
        meter.powers_after(None).last().expect("a power").0
    }

    #[test]
    fn the_power_of_each_reading_is_told_once_at_its_time() {
        let mut meter = Meter::default();
        meter.take(&told(10.0, 0.1)).expect("a reading");
        let first = newest(&meter);
        meter.take(&told(11.0, -0.2)).expect("a reading");
        let powers: Vec<_> = meter.powers_after(None).map(|(taken, power)| (taken.at.to_f64(), power.to_f64())).collect();
        assert_eq!(powers.len(), 2);
        assert!((powers[0].1 - 0.5).abs() < 1e-6, "{powers:?}");
        assert!((powers[1].1 + 1.0).abs() < 1e-6, "what flows back is negative: {powers:?}");
        assert_eq!(times(&meter, Some(&first)), [11.0]);
        assert_eq!(times(&meter, Some(&newest(&meter))), [0.0; 0], "nothing is told twice");
        assert_eq!(meter.power(), Some(power(&reading(-0.2))));
    }

    #[test]
    fn after_a_restart_only_the_new_powers_are_told() {
        let mut meter = Meter::default();
        meter.take(&told(100.0, 0.1)).expect("a reading");
        let before = newest(&meter);
        meter.take(&told(0.5, 0.3)).expect("a reading");
        assert_eq!(meter.reading, Some(reading(0.3)), "the newest is the one after the restart");
        assert_eq!(times(&meter, Some(&before)), [0.5]);
        assert_eq!(times(&meter, None), [0.5]);
    }

    #[test]
    fn a_model_that_started_anew_tells_powers_of_earlier_times_too() {
        let mut meter = Meter::default();
        meter.take(&told(0.5, 0.1)).expect("a reading");
        let before = newest(&meter);
        let mut meter = Meter::default();
        meter.take(&told(0.25, 0.3)).expect("a reading");
        assert_eq!(times(&meter, Some(&before)), [0.25], "a dongle that restarted 0.5 s after its start");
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
