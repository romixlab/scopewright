//! Measuring a track of numbers over time: each value holds until the next one.

use crate::{ItemDecoder, Tick, TrackReader};
use core::ops::Range;
use eventfull_store::StoreError;
use ww_quantity::{DynQuantity, DynUnit};
use ww_si::exact_units::Unit as _;
use ww_si::units::{Sample, Second};
use ww_si::ww_numeric::NumericValue;
use ww_si::{AnyQuantityOwned, Count, Prefix};

/// Ticks of the session's clock in a second.
const TICKS_PER_SECOND: f64 = 1e9;

/// What the numbers of a track came to over a range.
#[derive(Clone, Debug)]
pub struct Signal {
    /// The unit of the first number; every other one was converted to it.
    unit: DynUnit,
    min: Sampled,
    max: Sampled,
    /// The number in effect at the end.
    held: f64,
    /// When `held` began to be added up.
    since: Tick,
    /// Number times seconds, and its square times seconds.
    integral: f64,
    squares: f64,
    /// How many of the numbers start in the range.
    samples: Count<Sample, u64>,
    /// From the first number in effect to the end of the last.
    covered: Range<Tick>,
}

/// A number in the signal's unit, and as its item holds it.
#[derive(Clone, Debug)]
struct Sampled {
    number: f64,
    quantity: DynQuantity,
}

impl Signal {
    /// Measures the items of `reader` over `range`, in which the last value holds at most until `until`. `None` when
    /// no number is in effect there.
    ///
    /// # Errors
    ///
    /// [StoreError] when the store cannot read the track.
    pub fn over(reader: &TrackReader, decoder: &ItemDecoder, range: &Range<Tick>, until: Tick) -> Result<Option<Self>, StoreError> {
        let mut signal = None;
        let before = range.start.0.checked_sub(1).map(|at| reader.last_at(Tick(at))).transpose()?.flatten();
        if let Some(number) = before.and_then(|item| decoder.decode(&item.payload).number()) {
            signal = Self::begin(number, range.start, Count::new(0));
        }
        for item in reader.items(range)? {
            let item = item?;
            let Some(number) = decoder.decode(&item.payload).number() else {
                continue;
            };
            match &mut signal {
                Some(signal) => signal.add(number, item.start),
                None => signal = Self::begin(number, item.start, Count::new(1)),
            }
        }
        Ok(signal.map(|signal| signal.ended(range.end.min(until))))
    }

    fn begin(quantity: DynQuantity, at: Tick, samples: Count<Sample, u64>) -> Option<Self> {
        let unit = quantity.unit.clone();
        let sampled = Sampled { number: number_in(&quantity, &unit)?, quantity };
        Some(Self {
            unit,
            held: sampled.number,
            max: sampled.clone(),
            min: sampled,
            since: at,
            integral: 0.0,
            squares: 0.0,
            samples,
            covered: at..at,
        })
    }

    /// Takes the next number, from `at` on; one of another dimension does not count.
    fn add(&mut self, quantity: DynQuantity, at: Tick) {
        let Some(number) = number_in(&quantity, &self.unit) else { return };
        self.hold_until(at);
        self.held = number;
        self.samples = self.samples.checked_add(Count::new(1)).unwrap_or(self.samples);
        let sampled = Sampled { number, quantity };
        if number < self.min.number {
            self.min = sampled.clone();
        }
        if number > self.max.number {
            self.max = sampled;
        }
    }

    fn ended(mut self, at: Tick) -> Self {
        self.hold_until(at);
        self.covered.end = self.since;
        self
    }

    fn hold_until(&mut self, at: Tick) {
        let held = at.0.saturating_sub(self.since.0).max(0);
        #[expect(clippy::cast_precision_loss, reason = "a range of a recording is far below 2^53 ns")]
        let seconds = held as f64 / TICKS_PER_SECOND;
        self.integral += self.held * seconds;
        self.squares += self.held * self.held * seconds;
        self.since = self.since.max(at);
    }

    /// The smallest number, as its item holds it.
    pub fn min(&self) -> Option<AnyQuantityOwned> {
        self.any(&self.min)
    }

    /// The largest number, as its item holds it.
    pub fn max(&self) -> Option<AnyQuantityOwned> {
        self.any(&self.max)
    }

    /// The mean over time; the last number when they cover no time.
    pub fn mean(&self) -> Option<AnyQuantityOwned> {
        in_unit(self.per_time(self.integral).unwrap_or(self.held), &self.unit)
    }

    /// The root mean square over time; the size of the last number when they cover no time.
    pub fn rms(&self) -> Option<AnyQuantityOwned> {
        in_unit(self.per_time(self.squares).map_or(self.held.abs(), f64::sqrt), &self.unit)
    }

    /// The integral over time, in the unit times a second.
    pub fn integral(&self) -> Option<AnyQuantityOwned> {
        let second = DynUnit::from_expr(&Second::EXPR);
        in_unit(self.integral, &DynUnit::Times(Box::new(self.unit.clone()), Box::new(second)))
    }

    /// How many of its numbers start in the range measured.
    pub fn samples(&self) -> Count<Sample, u64> {
        self.samples
    }

    /// The part of the range in which a number was in effect.
    pub fn covered(&self) -> &Range<Tick> {
        &self.covered
    }

    fn per_time(&self, sum: f64) -> Option<f64> {
        let seconds = seconds_in(&self.covered);
        (seconds > 0.0).then(|| sum / seconds)
    }

    fn any(&self, sampled: &Sampled) -> Option<AnyQuantityOwned> {
        let Sampled { number, quantity } = sampled;
        if quantity.origin.is_some() {
            return in_unit(*number, &self.unit);
        }
        let (prefix, value) = quantity.si_parts().ok()?;
        Some(AnyQuantityOwned { prefix, value, unit: quantity.unit.to_si_expr()? })
    }
}

/// The length of `range` in seconds.
pub fn seconds_in(range: &Range<Tick>) -> f64 {
    #[expect(clippy::cast_precision_loss, reason = "a range of a recording is far below 2^53 ns")]
    let ticks = range.end.0.saturating_sub(range.start.0) as f64;
    ticks / TICKS_PER_SECOND
}

/// `quantity` as a number of `unit`, a point as its distance from absolute zero. `None` for another dimension.
fn number_in(quantity: &DynQuantity, unit: &DynUnit) -> Option<f64> {
    let number = if quantity.origin.is_none() && quantity.unit == *unit {
        quantity.to_f64()
    } else {
        if quantity.unit.dim()? != unit.dim()? {
            return None;
        }
        quantity.to_si_f64()? / unit.factor()?
    };
    number.is_finite().then_some(number)
}

fn in_unit(number: f64, unit: &DynUnit) -> Option<AnyQuantityOwned> {
    Some(AnyQuantityOwned {
        prefix: Prefix::Unit,
        value: NumericValue::F64(number),
        unit: unit.to_si_expr()?,
    })
}
