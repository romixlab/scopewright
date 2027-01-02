//! A burst as it is measured, and all of them as they are grouped.

use super::signal::{Rates, Samples};
use super::{By, Error, Settings};
use eventfull_core::{Burst, Tick};
use sw_burst_maths::{Compared, Decay, Feature, Measured, NoDecay, SHAPE_PARTS, Terms, group, measure};
use sw_items::burst_group::{GroupedBurst, NoDecayWhy};
use ww_si::Fixed;
use ww_si::exact_units::prefix::One;
use ww_si::exact_units::units::Ratio;

/// A burst of the input.
#[derive(Debug, Clone)]
pub(super) struct Found {
    pub(super) start: Tick,
    pub(super) end: Tick,
    /// Where the burst before it ended.
    pub(super) before: Option<Tick>,
    /// What the detector says of it.
    pub(super) burst: Burst,
}

/// A burst measured: its item without its group and its spacing, and its shape.
#[derive(Debug, Clone)]
pub(super) struct Row {
    start: Tick,
    end: Tick,
    item: GroupedBurst,
    shape: Option<[f64; SHAPE_PARTS]>,
}

/// The bursts measured, in order of time.
#[derive(Debug)]
pub(super) struct Rows {
    rows: Vec<Row>,
    /// Seconds a tick.
    tick: f64,
}

/// `value` in units of `U`.
fn fixed<U>(value: f64) -> Result<Fixed<U, One, f32>, Error> {
    #[expect(clippy::cast_possible_truncation, reason = "an item holds its values as f32")]
    let value = value as f32;
    if value.is_finite() {
        Fixed::try_new(value).ok().ok_or(Error::Range)
    } else {
        Err(Error::Range)
    }
}

/// The burst `found`, measured from its `samples`. One whose samples are not read keeps the sizes the detector found.
pub(super) fn row(found: &Found, samples: &Samples, (rates, terms): (Rates, Terms)) -> Result<Row, Error> {
    let measured = match samples {
        Samples::Read { quiet, burst } => measure(quiet, burst, terms).ok_or(NoDecayWhy::Missing),
        Samples::Missing => Err(NoDecayWhy::Missing),
        Samples::Long => Err(NoDecayWhy::Long),
    };
    let length = found.end.0.saturating_sub(found.start.0) as f64 * rates.tick;
    let bare = GroupedBurst {
        length: fixed(length)?,
        peak: found.burst.peak,
        rise: found.burst.rise,
        energy: found.burst.energy,
        decay: None,
        decay_error: None,
        second_decay: None,
        second_decay_error: None,
        quality: None,
        no_decay: measured.as_ref().err().copied(),
        frequency: None,
        spacing: None,
        group: None,
        distance: None,
    };
    let (item, shape) = match measured {
        Ok(measured) => (sized(bare, &measured, rates)?, measured.shape),
        Err(_) => (bare, None),
    };
    Ok(Row { start: found.start, end: found.end, item, shape })
}

/// `bare` with what was `measured`.
fn sized(bare: GroupedBurst, measured: &Measured, rates: Rates) -> Result<GroupedBurst, Error> {
    let sized = GroupedBurst {
        peak: fixed(measured.peak)?,
        rise: fixed(measured.rise * rates.sample)?,
        energy: fixed(measured.squares * rates.sample)?,
        frequency: measured.ring.map(|ring| fixed(ring / rates.sample)).transpose()?,
        ..bare
    };
    match measured.decay {
        Ok(decay) => decaying(sized, decay, rates),
        Err(why) => Ok(GroupedBurst { no_decay: Some(why_of(why)), ..sized }),
    }
}

/// `sized` with its `decay`.
fn decaying(sized: GroupedBurst, decay: Decay, rates: Rates) -> Result<GroupedBurst, Error> {
    let second = decay.second;
    Ok(GroupedBurst {
        decay: Some(fixed(decay.first.tau * rates.sample)?),
        decay_error: Some(fixed(decay.first.tau_error * rates.sample)?),
        second_decay: second.map(|term| fixed(term.tau * rates.sample)).transpose()?,
        second_decay_error: second.map(|term| fixed(term.tau_error * rates.sample)).transpose()?,
        quality: Some(fixed(decay.quality)?),
        ..sized
    })
}

const fn why_of(why: NoDecay) -> NoDecayWhy {
    match why {
        NoDecay::Silent => NoDecayWhy::Silent,
        NoDecay::Short => NoDecayWhy::Short,
        NoDecay::Steady => NoDecayWhy::Steady,
        NoDecay::Irregular => NoDecayWhy::Irregular,
    }
}

impl Rows {
    /// None yet, on a clock of `tick` seconds a tick.
    pub(super) const fn on(tick: f64) -> Self {
        Self { rows: Vec::new(), tick }
    }

    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }

    /// Adds the burst `row`, which starts at or after the last.
    pub(super) fn push(&mut self, row: Row) {
        self.rows.push(row);
    }

    /// Every burst with its spacing and its group by `settings`, in order of time.
    pub(super) fn grouped(&mut self, settings: &Settings) -> Result<Vec<(Tick, Tick, GroupedBurst)>, Error> {
        self.space()?;
        let groups = group(&self.features(settings), &settings.asked()).map_err(Error::Groups)?;
        let with_group = |(row, placed): (&Row, Option<sw_burst_maths::Placed>)| {
            let distance = placed.as_ref().map(|placed| fixed::<Ratio>(placed.distance)).transpose()?;
            let item = GroupedBurst { group: placed.map(|placed| placed.group), distance, ..row.item };
            Ok((row.start, row.end, item))
        };
        self.rows.iter().zip(groups.placed).map(with_group).collect()
    }

    /// Gives each burst the time since the start of the one before; the first the time to the next.
    fn space(&mut self) -> Result<(), Error> {
        let starts: Vec<i64> = self.rows.iter().map(|row| row.start.0).collect();
        let gaps: Vec<f64> = starts
            .windows(2)
            .filter_map(|pair| Some(pair.last()?.saturating_sub(*pair.first()?) as f64 * self.tick))
            .collect();
        let of_each = gaps.first().into_iter().chain(&gaps);
        for (row, gap) in self.rows.iter_mut().zip(of_each) {
            row.item.spacing = Some(fixed(*gap)?);
        }
        Ok(())
    }

    /// What `settings` compare the bursts by.
    fn features(&self, settings: &Settings) -> Vec<Feature> {
        type Size = fn(&GroupedBurst) -> Option<f64>;
        let sizes: [(bool, Size); 6] = [
            (settings.sizes.length, |item| Some(f64::from(item.length.get()))),
            (settings.sizes.peak, |item| Some(f64::from(item.peak.get()))),
            (settings.sizes.energy, |item| Some(f64::from(item.energy.get()))),
            (settings.sizes.decay, |item| item.decay.map(|value| f64::from(value.get()))),
            (settings.sizes.frequency, |item| item.frequency.map(|value| f64::from(value.get()))),
            (settings.sizes.spacing, |item| item.spacing.map(|value| f64::from(value.get()))),
        ];
        let size = |size: Size| Feature {
            compared: Compared::Size,
            values: self.rows.iter().map(|row| size(&row.item).unwrap_or(f64::NAN)).collect(),
        };
        let part = |at: usize| Feature {
            compared: Compared::Part,
            values: self
                .rows
                .iter()
                .map(|row| row.shape.and_then(|shape| shape.get(at).copied()).unwrap_or(f64::NAN))
                .collect(),
        };
        let mut features = Vec::new();
        if settings.by != By::Shape {
            features.extend(sizes.into_iter().filter(|(is_on, _)| *is_on).map(|(_, of)| size(of)));
        }
        if settings.by != By::Sizes {
            features.extend((0..SHAPE_PARTS).map(part));
        }
        features
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::burst_groups::Sizes;

    const RATES: Rates = Rates { sample: 1e-3, tick: 1e-6 };

    fn found(start: i64, samples: i64) -> Found {
        let number = |value| Fixed::try_new(value).expect("a number");
        Found {
            start: Tick(start),
            end: Tick(start + samples * 1_000),
            before: None,
            burst: Burst {
                peak: number(0.5),
                rise: Fixed::try_new(0.002).expect("a number"),
                energy: Fixed::try_new(0.01).expect("a number"),
                centroid: Fixed::try_new(100.0).expect("a number"),
                ratio: number(20.0),
                cut: false,
            },
        }
    }

    /// 200 samples that fall to 1/e in `tau` samples from a height of `peak`.
    fn falling(peak: f64, tau: f64) -> Samples {
        let burst = (0..200_i32).map(|at| peak * (-f64::from(at) / tau).exp()).collect();
        Samples::Read { quiet: vec![0.0; 64], burst }
    }

    fn settings() -> Settings {
        Settings {
            second: false,
            by: By::Sizes,
            sizes: Sizes {
                length: false,
                peak: true,
                energy: false,
                decay: true,
                frequency: false,
                spacing: false,
            },
            groups: None,
            least: None,
            reach: Fixed::new(350),
            span: None,
            instance: 0,
        }
    }

    fn rows(samples: impl IntoIterator<Item = Samples>) -> Rows {
        let mut rows = Rows::on(RATES.tick);
        for (at, samples) in samples.into_iter().enumerate() {
            let start = i64::try_from(at).expect("a few") * 1_000_000;
            rows.push(row(&found(start, 200), &samples, (RATES, Terms::One)).expect("it is measured"));
        }
        rows
    }

    #[test]
    fn a_burst_tells_its_decay_in_seconds() {
        let mut rows = rows([falling(0.8, 30.0)]);
        let bursts = rows.grouped(&settings()).expect("they are compared");
        let [(_, _, burst)] = bursts.as_slice() else {
            panic!("one burst: {bursts:?}")
        };
        let decay = burst.decay.expect("it decays").get();
        assert!((decay - 0.03).abs() < 1e-3, "{decay} s");
        assert!((burst.length.get() - 0.2).abs() < 1e-6, "{burst:?}");
        assert_eq!((burst.no_decay, burst.group, burst.spacing), (None, None, None), "one burst is no group");
    }

    #[test]
    fn a_burst_without_samples_keeps_what_the_detector_said_and_says_why() {
        let mut rows = rows([Samples::Missing, Samples::Long]);
        let bursts = rows.grouped(&settings()).expect("they are compared");
        let whys: Vec<_> = bursts.iter().map(|(_, _, burst)| (burst.no_decay, burst.decay, burst.peak.get())).collect();
        assert_eq!(whys, [(Some(NoDecayWhy::Missing), None, 0.5), (Some(NoDecayWhy::Long), None, 0.5)]);
    }

    #[test]
    fn two_kinds_of_bursts_are_two_groups_and_every_one_has_its_spacing() {
        let kinds = (0..24_i32).map(|at| {
            let little = 1.0 + 0.01 * f64::from(at % 5);
            if at % 3 == 0 {
                falling(0.5 * little, 12.0 * little)
            } else {
                falling(0.5 * little, 40.0 * little)
            }
        });
        let mut rows = rows(kinds);
        let bursts = rows.grouped(&settings()).expect("they are compared");
        for (at, (_, _, burst)) in bursts.iter().enumerate() {
            let wanted = if at % 3 == 0 { 2 } else { 1 };
            assert_eq!(burst.group.map(|group| group.get()), Some(wanted), "burst {at}: {burst:?}");
            assert_eq!(burst.spacing.map(|spacing| spacing.get()), Some(1.0), "burst {at}");
        }
    }

    #[test]
    fn no_burst_is_no_group() {
        assert!(Rows::on(RATES.tick).grouped(&settings()).expect("none is no error").is_empty());
    }
}
