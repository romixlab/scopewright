//! Series tracks of a capture: samples on a fixed grid of the host clock, such as the samples of a sound file.

use eventfull_core::{ItemsOwned, TrackKindOwned};
use std::num::{NonZeroU16, NonZeroU32};
use wire_weaver::shrink_wrap::UNib32;
use ww_si::Magnitude;
use ww_si::exact_units::Ratio64;
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{ClockNum, DimensionOwned, Element, ElementDesc, GridDefOwned, Segment, TrackDefOwned, TrackNum, TrackRepeat, TypeRefOwned};
use ww_version::{FullVersionOwned, VersionOwned};

/// The crate whose units a reader knows by their names.
const UNITS_CRATE: &str = "ww_si";
/// The finest summary nodes of a series track hold 2^this samples: 64, as eventfull's own series do.
const SUMMARY_BASE_SHIFT: u8 = 6;

/// The shape of a series track: where it sits and what each sample holds.
#[derive(Clone, Copy, Debug)]
pub struct SeriesTrack<'a> {
    /// The track's label, also the first segment of its key.
    pub label: &'a str,
    /// What tells it from the other tracks of its label, in ascending order of name.
    pub dimensions: &'a [(&'a str, &'a str)],
    /// The values of each sample, one per channel.
    pub channels: NonZeroU16,
    /// The scalar each value is stored as.
    pub element: Element,
    /// Samples a second: the period on the host clock is exact, 1 GHz over it.
    pub rate: NonZeroU32,
    /// What a stored number is worth: 2^-15 for full-scale 16-bit sound, 1 for a float.
    pub scale: Magnitude,
}

impl<'a> SeriesTrack<'a> {
    /// The same track by its period on a clock of `ticks_per_second`.
    pub(crate) fn paced(&self, ticks_per_second: Ratio64) -> PacedTrack<'a> {
        let rate = Ratio64::new(u64::from(self.rate.get()), 1).expect("a rate over 1 is a ratio");
        PacedTrack {
            label: self.label,
            dimensions: self.dimensions,
            channels: self.channels,
            element: self.element,
            period: ticks_per_second.checked_div(rate).expect("the host clock's second over a rate above 0 is a ratio"),
            scale: self.scale,
            unit: None,
        }
    }
}

/// The shape of a series track of any pace, its numbers in a unit.
#[derive(Clone, Copy, Debug)]
pub struct PacedTrack<'a> {
    /// The track's label, also the first segment of its key.
    pub label: &'a str,
    /// What tells it from the other tracks of its label, in ascending order of name.
    pub dimensions: &'a [(&'a str, &'a str)],
    /// The values of each sample, one per channel.
    pub channels: NonZeroU16,
    /// The scalar each value is stored as.
    pub element: Element,
    /// The ticks of the host clock from one sample to the next, exact.
    pub period: Ratio64,
    /// What a stored number is worth in the unit.
    pub scale: Magnitude,
    /// The unit's name in `ww_si`, without a prefix: `Volt`; `None` for plain numbers.
    pub unit: Option<&'a str>,
}

impl PacedTrack<'_> {
    /// The track's definition as track `number` on clock `clock`.
    pub(crate) fn def(&self, number: u32, clock: u32) -> TrackDefOwned {
        let mut segments = vec![Segment::Name(self.label)];
        segments.extend(self.dimensions.iter().map(|(_, value)| Segment::Name(value)));
        let element = ElementDesc::of(self.element);
        TrackDefOwned {
            number: TrackNum::new(number),
            key: ww_tape::track_key(crate::TRACK_KEY_ROOT, &segments),
            clock: ClockNum::new(clock),
            dimensions: self
                .dimensions
                .iter()
                .map(|(name, value)| DimensionOwned { name: (*name).into(), value: (*value).into() })
                .collect(),
            items: ItemsOwned::Numbers { element, unit: self.unit.map(unit_of) },
            label: self.label.into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Series(GridDefOwned {
                channels: UNib32(u32::from(self.channels.get())),
                period: self.period,
                scale: self.scale,
                summaries: Some(SeriesSummarySpec {
                    base_shift: SUMMARY_BASE_SHIFT,
                    stats: SeriesStats::all(element),
                    clip: None,
                }),
                media: None,
                axes: Vec::new(),
            }),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        }
    }
}

/// The unit `name` of `ww_si` as a track names it: by its name, which every reader knows without a definition.
fn unit_of(name: &str) -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: FullVersionOwned::new(UNITS_CRATE.to_owned(), VersionOwned::new(0, 0, 0)),
        path: name.to_owned(),
        wire: None,
    }
}
