//! Series tracks of a capture: samples on a fixed grid of the host clock, such as the samples of a sound file.

use eventfull_core::{ItemsOwned, TrackKindOwned};
use std::num::{NonZeroU16, NonZeroU32};
use wire_weaver::shrink_wrap::UNib32;
use ww_si::Magnitude;
use ww_si::exact_units::Ratio64;
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{ClockNum, DimensionOwned, Element, ElementDesc, GridDefOwned, Segment, TrackDefOwned, TrackNum, TrackRepeat};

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

impl SeriesTrack<'_> {
    /// The track's definition as track `number` on clock `clock` of `ticks_per_second`.
    ///
    /// # Panics
    ///
    /// When the clock ticks so fast that its second over the rate is no ratio of 64-bit numbers.
    pub fn def(&self, number: u32, clock: u32, ticks_per_second: Ratio64) -> TrackDefOwned {
        let mut segments = vec![Segment::Name(self.label)];
        segments.extend(self.dimensions.iter().map(|(_, value)| Segment::Name(value)));
        let element = ElementDesc::of(self.element);
        let rate = Ratio64::new(u64::from(self.rate.get()), 1).expect("a rate over 1 is a ratio");
        let period = ticks_per_second.checked_div(rate).expect("the host clock's second over a rate above 0 is a ratio");
        TrackDefOwned {
            number: TrackNum::new(number),
            key: ww_tape::track_key(sw_track_defs::TRACK_KEY_ROOT, &segments),
            clock: ClockNum::new(clock),
            dimensions: self
                .dimensions
                .iter()
                .map(|(name, value)| DimensionOwned { name: (*name).into(), value: (*value).into() })
                .collect(),
            items: ItemsOwned::Numbers { element, unit: None },
            label: self.label.into(),
            repeat: TrackRepeat::Stream,
            kind: TrackKindOwned::Series(GridDefOwned {
                channels: UNib32(u32::from(self.channels.get())),
                period,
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
