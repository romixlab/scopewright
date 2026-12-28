//! What tracks of generated data hold beside those of values (SCR-13): plain series of levels and of single-precision
//! numbers, and the frames of a bus. Each is defined as a recording of it is, so whoever reads such a
//! track reads these alike.

use crate::made::{Unfit, WrongTrack};
use core::num::{NonZeroU16, NonZeroU32};
use sw_api_types::{SessionTime, TrackId};
use sw_capture::eventfull_store::{EventsWriter, SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, EventsTrack, SeriesTrack, Tick, TrackHints};
use sw_capture_api::BusRate;
use ww_si::exact_units::Ratio64;
use ww_si::units::{Byte, Sample};
use ww_si::{Count, Magnitude};
use ww_tape::Element;

/// The nanoseconds of a second.
const NANOS_A_SECOND: Ratio64 = Ratio64::int(1_000_000_000).expect("above zero");

/// What each number of a plain series is kept as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlainElement {
    /// A level, high or low.
    Level,
    /// A number in single precision.
    Single,
}

/// A series of plain numbers at a whole rate, as a sound card or a logic analyser records one.
#[derive(Clone, Copy, Debug)]
pub struct PlainSeries {
    /// When the first sample is taken.
    pub start: SessionTime,
    /// Samples a second.
    pub rate: NonZeroU32,
    /// The numbers of each.
    pub channels: NonZeroU16,
    /// What each is kept as.
    pub element: PlainElement,
}

impl PlainSeries {
    /// The nanoseconds from one sample to the next, exact.
    pub(crate) fn period(&self) -> Ratio64 {
        let rate = Ratio64::new(u64::from(self.rate.get()), 1).expect("a rate over 1 is a ratio");
        NANOS_A_SECOND.checked_div(rate).expect("a second over a rate above 0 is a ratio")
    }

    /// Adds it to the run `capture` writes under `label`, told from others by `dimensions`: its id and its writer.
    pub(crate) fn add(
        &self,
        capture: &mut Capture,
        (label, dimensions): (&str, &[(&str, &str)]),
    ) -> Result<(TrackId, SeriesWriter), CaptureError> {
        let shape = SeriesTrack {
            label,
            dimensions,
            channels: self.channels,
            element: match self.element {
                PlainElement::Level => Element::Bool,
                PlainElement::Single => Element::F32,
            },
            rate: self.rate,
            scale: Magnitude::ONE,
        };
        capture.add_series(&shape, Tick(self.start.raw()), TrackHints::default())
    }
}

/// Spans of the frames of a bus, whose item crate's bundle the session's store carries.
#[derive(Clone, Copy, Debug)]
pub struct BusSpans {
    /// The shape of their track: its label and dimensions stand beside those that tell made tracks apart.
    pub shape: EventsTrack<'static>,
    /// What the name of the track is as a dimension, such as `bus`: it sorts before `index`.
    pub named_by: &'static str,
    /// The bus's bit rate, by which a frame ends.
    pub rate: BusRate,
}

impl BusSpans {
    /// Adds a track of them to the run `capture` writes, named `name`: its id and its writer.
    pub(crate) fn add(
        &self,
        capture: &mut Capture,
        (name, dimensions): (&str, &[(&str, &str)]),
    ) -> Result<(TrackId, EventsWriter), CaptureError> {
        let mut all = vec![(self.named_by, name)];
        all.extend_from_slice(dimensions);
        capture.add_events(&EventsTrack { dimensions: &all, ..self.shape }, TrackHints::default())
    }
}

/// Levels of digital lines, each by itself as a store takes them.
///
/// They are made of the bytes of a call before the lock of the tapes, which every other writer and the window wait for.
#[derive(Clone, Debug)]
pub struct Levels {
    /// All of one sample before those of the next.
    each: Vec<bool>,
    samples: Count<Sample, u64>,
}

impl Levels {
    /// Those of `bytes`, a byte a sample whose bit 0 is the first of `lines`.
    #[must_use]
    pub fn of(bytes: &[u8], lines: NonZeroU16) -> Self {
        let mut each = Vec::with_capacity(bytes.len() * usize::from(lines.get()));
        for sample in bytes {
            each.extend((0..lines.get()).map(|line| (u32::from(*sample) >> line) & 1 == 1));
        }
        Self { each, samples: Count::new(bytes.len() as u64) }
    }
}

/// What the samples of a call are.
#[derive(Clone, Copy, Debug)]
pub enum SampleValues<'s> {
    /// Numbers in the track's unit, all of one sample before those of the next.
    Numbers(&'s [f64]),
    /// Levels of the track's lines.
    Levels(&'s Levels),
}

impl SampleValues<'_> {
    /// Whether there are none.
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Self::Numbers(numbers) => numbers.is_empty(),
            Self::Levels(levels) => levels.samples.get() == 0,
        }
    }

    /// How many samples of `channels` they are.
    pub(crate) fn count(&self, channels: NonZeroU16) -> Result<Count<Sample, u64>, Unfit> {
        match self {
            Self::Numbers(numbers) => {
                let of_each = usize::from(channels.get());
                if !numbers.len().is_multiple_of(of_each) {
                    return Err(Unfit::PartOfSample(channels));
                }
                Ok(Count::new((numbers.len() / of_each) as u64))
            }
            Self::Levels(levels) => Ok(levels.samples),
        }
    }

    /// The most bytes they take in a store.
    pub(crate) fn size(&self) -> Count<Byte, u64> {
        Count::new(match self {
            Self::Numbers(numbers) => size_of_val(*numbers) as u64,
            Self::Levels(levels) => levels.samples.get(),
        })
    }

    /// Whether a series kept as `element` takes them; `None` is one of values in double precision.
    pub(crate) fn fit(&self, element: Option<PlainElement>) -> Result<(), Unfit> {
        match (self, element) {
            (Self::Numbers(_), Some(PlainElement::Level)) => Err(Unfit::Track(WrongTrack::IsLevels)),
            (Self::Levels(_), Some(PlainElement::Level)) => Ok(()),
            (Self::Levels(_), _) => Err(Unfit::Track(WrongTrack::NotLevels)),
            (Self::Numbers(numbers), Some(PlainElement::Single)) if numbers.iter().any(|number| !single(*number).is_finite()) => {
                Err(Unfit::PastSingle)
            }
            (Self::Numbers(_), _) => Ok(()),
        }
    }

    /// Writes them, which [Self::fit] took, to `writer` of a series kept as `element`.
    pub(crate) fn write(&self, writer: &mut SeriesWriter, element: Option<PlainElement>) -> Result<(), StoreError> {
        match (self, element) {
            (Self::Numbers(numbers), Some(PlainElement::Single)) => {
                let singles: Vec<f32> = numbers.iter().map(|number| single(*number)).collect();
                writer.push_samples(&singles)
            }
            (Self::Numbers(numbers), _) => writer.push_samples(numbers),
            (Self::Levels(levels), _) => writer.push_samples(&levels.each),
        }
    }
}

/// `number` in single precision, the nearest there is; infinite past its range.
fn single(number: f64) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a track of single-precision numbers keeps the nearest one"
    )]
    let single = number as f32;
    single
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: NonZeroU16 = NonZeroU16::new(2).expect("above 0");

    #[test]
    fn a_byte_is_a_sample_of_every_line_and_numbers_come_whole() {
        let levels = Levels::of(&[1, 2, 3], TWO);
        assert_eq!(levels.each, [true, false, false, true, true, true]);
        assert_eq!(SampleValues::Levels(&levels).count(TWO), Ok(Count::new(3)));
        assert_eq!(SampleValues::Numbers(&[1.0, 2.0]).count(TWO), Ok(Count::new(1)));
        assert_eq!(SampleValues::Numbers(&[1.0]).count(TWO), Err(Unfit::PartOfSample(TWO)));
    }

    #[test]
    fn each_series_takes_what_it_keeps() {
        let one = Levels::of(&[1], NonZeroU16::MIN);
        let (numbers, levels) = (SampleValues::Numbers(&[1.0]), SampleValues::Levels(&one));
        assert_eq!(numbers.fit(None), Ok(()));
        assert_eq!(numbers.fit(Some(PlainElement::Single)), Ok(()));
        assert_eq!(numbers.fit(Some(PlainElement::Level)), Err(Unfit::Track(WrongTrack::IsLevels)));
        assert_eq!(levels.fit(Some(PlainElement::Level)), Ok(()));
        assert_eq!(levels.fit(None), Err(Unfit::Track(WrongTrack::NotLevels)));
        assert_eq!(SampleValues::Numbers(&[1e300]).fit(Some(PlainElement::Single)), Err(Unfit::PastSingle));
    }

    #[test]
    fn the_period_of_a_whole_rate_is_exact() {
        let series = PlainSeries {
            start: SessionTime::new(ww_si::Nanos::new(0)),
            rate: NonZeroU32::new(48_000).expect("above 0"),
            channels: NonZeroU16::MIN,
            element: PlainElement::Single,
        };
        assert_eq!(series.period(), Ratio64::new(62_500, 3).expect("a ratio"));
    }
}
