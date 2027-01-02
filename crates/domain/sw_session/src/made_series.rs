//! The track of a series a caller makes (SCR-1): samples of any exact pace, their numbers in a unit.
//!
//! [sw_capture::SeriesTrack] is a series at a whole rate and of plain numbers, as a sound file's is.

use crate::made::NewSeries;
use sw_api_types::TrackId;
use sw_capture::eventfull_store::describe::track_def_id;
use sw_capture::eventfull_store::{SeriesChain, SeriesWriter};
use sw_capture::{Capture, CaptureError, Tick, TrackHints};
use ww_api::prelude::UNib32;
use ww_tape::summary::{SeriesStats, SeriesSummarySpec};
use ww_tape::{
    ClockNum, DimensionOwned, Element, ElementDesc, GridDefOwned, ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum,
    TrackRepeat, TypeRefOwned,
};
use ww_version::{FullVersionOwned, VersionOwned};

/// The root of the keys of made series.
const KEY_ROOT: u64 = 0x5357_4d61_6465_5365;
/// The crate whose units a reader knows by their names.
const UNITS_CRATE: &str = "ww_si";
/// The finest summary nodes hold 2^this samples: 64, as eventfull's own series do.
const SUMMARY_BASE_SHIFT: u8 = 6;

/// A track's label, and its dimensions in ascending order of name.
type Named<'a> = (&'a str, &'a [(&'a str, &'a str)]);

/// Adds the track `named` of `series` to the run `capture` writes: its id and its writer.
pub(crate) fn add(capture: &mut Capture, named: Named<'_>, series: &NewSeries) -> Result<(TrackId, SeriesWriter), CaptureError> {
    let (writer, clock) = capture.writer();
    let def = def(named, series, TrackNum::new(writer.next_track_number()?), clock);
    let id = track_def_id(&def);
    writer.hint(id, TrackHints::default())?;
    let samples = writer.add_series_track(&def, Tick(series.start.raw()), None, SeriesChain::Own)?;
    Ok((id, samples))
}

/// The definition of the track `named` of `series`, as track `number` on `clock`.
fn def((label, dimensions): Named<'_>, series: &NewSeries, number: TrackNum, clock: ClockNum) -> TrackDefOwned {
    let mut segments = vec![Segment::Name(label)];
    segments.extend(dimensions.iter().map(|(_, value)| Segment::Name(value)));
    let element = ElementDesc::of(Element::F64);
    let grid = GridDefOwned {
        channels: UNib32(u32::from(series.channels.get())),
        period: series.period,
        scale: series.scale,
        summaries: Some(SeriesSummarySpec {
            base_shift: SUMMARY_BASE_SHIFT,
            stats: SeriesStats::all(element),
            clip: None,
        }),
        media: None,
        axes: Vec::new(),
    };
    let dimension = |(name, value): &(&str, &str)| DimensionOwned { name: (*name).to_owned(), value: (*value).to_owned() };
    TrackDefOwned {
        number,
        key: ww_tape::track_key(KEY_ROOT, &segments),
        clock,
        dimensions: dimensions.iter().map(dimension).collect(),
        items: ItemsOwned::Numbers { element, unit: series.unit.as_deref().map(unit_of) },
        label: label.to_owned(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Series(grid),
        owner: [0; 32],
        relations: Vec::new(),
        defined_twice: false,
    }
}

/// The unit `name` of `ww_si` as a track names it: by its name, which every reader knows without a definition.
#[must_use]
pub fn unit_of(name: &str) -> TypeRefOwned {
    TypeRefOwned {
        bundle: Vec::new(),
        krate: FullVersionOwned::new(UNITS_CRATE.to_owned(), VersionOwned::new(0, 0, 0)),
        path: name.to_owned(),
        wire: None,
    }
}
