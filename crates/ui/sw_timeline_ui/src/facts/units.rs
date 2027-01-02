//! The units of the numbers in the items of a track, where only an item tells: a signal of a DBC file keeps its unit beside
//! each value. One item of a lane is read, once its graph shows something.

use eventfull_timeline::surface::Body;
use eventfull_timeline::widget::Timeline;
use eventfull_view::decode::Decoders;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_capture::eventfull_store::{LaneTrack, Store, StoreSnapshot, Tracks};
use sw_capture::{RunId, TrackId};

/// Which of `lanes` draw a value on `timeline`: their tracks hold an item.
pub(super) fn drawn<'a>(timeline: &Timeline, lanes: impl Iterator<Item = &'a LaneTrack>) -> Vec<LaneTrack> {
    let draws = |lane: &LaneTrack| matches!(timeline.body(*lane), Some(Body::Series(series)) if series.seen.whole().is_some());
    lanes.copied().filter(draws).collect()
}

/// The unit of each of `lanes` of `tracks`, by the first item of its track, which `decoders` read; empty for a plain number
/// and where no item reads.
pub(super) fn read(store: &Store, decoders: &Decoders, (tracks, lanes): (&Tracks, Vec<LaneTrack>)) -> BTreeMap<LaneTrack, String> {
    // those being written: their first items may be in no file yet
    let written = store.snapshot().unwrap_or_default();
    let unit = |lane: LaneTrack| unit_of((store, &written), decoders, (tracks, lane)).unwrap_or_default();
    lanes.into_iter().map(|lane| (lane, unit(lane))).collect()
}

/// The unit of the number that `lane` draws; `None` where its first item does not tell.
fn unit_of(stored: (&Store, &StoreSnapshot), decoders: &Decoders, (tracks, lane): (&Tracks, LaneTrack)) -> Option<String> {
    let field = tracks.field(lane)?;
    let items = field.stored();
    let described = stored.0.described(items.run).ok()?;
    let decoder = decoders.for_described_def(described.track_by_id(items.id)?, &described);
    let (payload, flags) = first_item(stored, (items.run, items.id))?;
    let (_, number) = decoder.number_with_unit(&payload, flags, &field.path)?;
    Some(number.symbol().to_owned())
}

/// The bytes and the flags of the first item of `track` in `run`; `None` for a track without one, or that does not read.
fn first_item((store, written): (&Store, &StoreSnapshot), (run, track): (RunId, TrackId)) -> Option<(Vec<u8>, u32)> {
    let item = if let Some(run) = written.runs.get(&run) {
        run.tracks.get(&track)?.reads(Arc::clone(store.cache())).ok()?.get(0).ok()?
    } else {
        store.read_run(run).ok()?.chain_of(track).event_reads(track).ok()?.get(0).ok()?
    };
    item.map(|item| (item.payload, item.flags))
}
