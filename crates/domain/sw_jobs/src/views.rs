//! Which track a view of the timeline's data can show, said when it is opened: `layouts.open_widget` refuses a view of
//! a track it could draw nothing of, and says what is missing.

use crate::xy::XY_VIEW;
use eventfull_core::{EventsDef, TrackKindOwned};
use eventfull_store::Store;
use sw_api_types::{SeriesChannel, TrackPair, TrackRef};
use sw_producers::series::Series;
use ww_tape::TrackDefOwned;

/// The kind of the Spectrum view in a layout.
pub const SPECTRUM_VIEW: &str = "spectrum-view";
/// The kind of the event table in a layout.
pub const EVENT_TABLE: &str = "event-table";
/// The kind of the histogram in a layout.
pub const EVENT_HISTOGRAM: &str = "event-histogram";

/// Why a view is not opened on its tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotShown {
    /// The project holds no such track.
    Unknown,
    /// The view draws samples, and the track holds none, or none it draws.
    NoSamples(TrackRef),
    /// The view shows events, and the track holds samples.
    NoEvents(TrackRef),
    /// The track has only so many channels.
    NoChannel(TrackRef, u32),
}

/// Whether the XY view draws `pair` of `store`: two channels of real numbers. Another kind takes any pair.
///
/// # Errors
///
/// [NotShown] for a pair it does not draw, naming the track.
pub fn shows_pair(store: &Store, kind: &str, pair: TrackPair) -> Result<(), NotShown> {
    if kind != XY_VIEW {
        return Ok(());
    }
    [pair.x, pair.y].into_iter().try_for_each(|side: SeriesChannel| {
        let track = TrackRef { run: side.run, track: side.track };
        let _known = def_of(store, track)?;
        let series = Series::of_numbers(store, (track.run, track.track)).filter(Series::is_real);
        let channels = series.ok_or(NotShown::NoSamples(track))?.channels.get();
        if u32::from(side.channel) < channels {
            Ok(())
        } else {
            Err(NotShown::NoChannel(track, channels))
        }
    })
}

/// Whether a view of `kind` shows `track` of `store`: the spectrum a series of samples, the table and the histogram
/// events, the chart any lane that is there, for it says itself what it lacks. Another kind takes any track.
///
/// # Errors
///
/// [NotShown] for a track it does not show.
pub fn shows(store: &Store, kind: &str, track: TrackRef) -> Result<(), NotShown> {
    match kind {
        SPECTRUM_VIEW => {
            let _known = def_of(store, track)?;
            let series = Series::of_numbers(store, (track.run, track.track));
            series.map(drop).ok_or(NotShown::NoSamples(track))
        }
        sw_chart_tracks::CHART_VIEW => def_of(store, track).map(drop),
        EVENT_TABLE | EVENT_HISTOGRAM => match def_of(store, track)?.kind {
            TrackKindOwned::Events(EventsDef { .. }) => Ok(()),
            _ => Err(NotShown::NoEvents(track)),
        },
        _ => Ok(()),
    }
}

/// The definition of `track`.
fn def_of(store: &Store, track: TrackRef) -> Result<TrackDefOwned, NotShown> {
    let described = store.described(track.run).ok();
    described.and_then(|run| run.track_by_id(track.track).cloned()).ok_or(NotShown::Unknown)
}
