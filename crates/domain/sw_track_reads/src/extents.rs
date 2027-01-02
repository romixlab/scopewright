//! Over which times the recordings of a track have items, for a read that spreads its moments over them (TL-386).

use super::held::{Found, PlacedRun};
use super::{Held, Opened, Reply, TrackHost, marks, spanned, time, unread};
use sw_api_types::{TimeRange, TrackId};

/// From the first item to the end of the last, of each recording of `track` that has any, by their start. A recording that does not
/// read is logged and left out.
///
/// # Errors
///
/// An internal error when the store does not read.
pub fn extents_of(session: &impl TrackHost, track: TrackId) -> Reply<Vec<TimeRange>> {
    let mut held = Held::of(session)?;
    let mut extents = Vec::new();
    for run in held.runs_from(None)? {
        let placed = match held.place(session, run) {
            Ok(placed) => placed,
            Err(error) => {
                marks::not_read(&error);
                continue;
            }
        };
        for found in placed.found.iter().filter(|found| found.info.track.track == track) {
            // what does not read is logged where it fails
            extents.extend(extent(&held, (&placed, found)).ok().flatten());
        }
    }
    extents.sort_by_key(|extent| extent.start.raw());
    Ok(extents)
}

/// From the first item of the track `found` of `run` to the end of its last; `None` without one.
fn extent(held: &Held, (run, found): (&PlacedRun, &Found)) -> Reply<Option<TimeRange>> {
    let Some(source) = run.source(found) else {
        return Ok(None);
    };
    let opened = Opened::open(found, (source, held.clock_place(found)?), run.written.as_ref())?;
    let spanned = spanned(&opened.reader).map_err(|error| unread(&error))?;
    Ok(spanned.map(|spanned| TimeRange {
        start: time(spanned.start),
        end: time(spanned.end.max(spanned.start)),
    }))
}
