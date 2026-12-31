//! Where a packet stands: its place in time, by which the commands name it, and its number on its track, by which the
//! views of the timeline share what is selected.

use crate::streams::{frames_of, is_frames};
use sw_api_types::{ItemRef, SessionTime, TrackRef};
use sw_capture::eventfull_store::{Store, StoreError};
use sw_capture::{CaptureError, Captures, Tick};
use sw_capture_api::ItemPlace;
use sw_items::net::{Frame, FrameNumber};
use sw_track_reads::{tick, time};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::Index;

/// How many packet lanes may lie one under another between a packet and its capture.
pub(crate) const LANES_DEEP_MAX: usize = 16;

/// The place of `item`; `None` for one that is not there, or whose run has no place on the session's clock.
///
/// # Errors
///
/// The store's.
pub fn place_of(captures: &Captures, item: ItemRef) -> Result<Option<ItemPlace>, CaptureError> {
    let Some(run) = captures.place_of(item.run)? else { return Ok(None) };
    let held = captures.store().read_run(item.run)?;
    let reads = held.chain_of(item.track).event_reads(item.track)?;
    let Some(times) = reads.times(item.ordinal)? else { return Ok(None) };
    let first = reads.lower_bound(times.start)?;
    Ok(Some(ItemPlace {
        track: TrackRef { run: item.run, track: item.track },
        at: time(Tick(times.start.saturating_add(run.shift.0))),
        nth: Index::new(item.ordinal.saturating_sub(first)),
    }))
}

/// The item at `place`, as the views of the timeline name it; `None` for one that is not there.
///
/// # Errors
///
/// The store's.
pub fn item_of(captures: &Captures, place: ItemPlace) -> Result<Option<ItemRef>, CaptureError> {
    let TrackRef { run, track } = place.track;
    let Some(of_run) = captures.place_of(run)? else { return Ok(None) };
    let held = captures.store().read_run(run)?;
    let reads = held.chain_of(track).event_reads(track)?;
    let start = tick(place.at).0.saturating_sub(of_run.shift.0);
    let ordinal = reads.lower_bound(start)?.saturating_add(place.nth.get());
    let is_there = reads.times(ordinal)?.is_some_and(|times| times.start == start);
    Ok(is_there.then_some(ItemRef { run, track, ordinal }))
}

/// The packet of `track` that `item` is: itself on its own track; on another of the same capture, such as a packet lane, the
/// one with its number. `None` where `item` is no packet of that capture, or `track` does not hold it.
///
/// # Errors
///
/// The store's.
pub fn same_packet(captures: &Captures, item: ItemRef, track: TrackRef) -> Result<Option<ItemPlace>, CaptureError> {
    let store = captures.store();
    let own = TrackRef { run: item.run, track: item.track };
    if own == track {
        return place_of(captures, item);
    }
    if !share_capture(store, own, track)? {
        return Ok(None);
    }
    let Some(place) = place_of(captures, item)? else { return Ok(None) };
    let Some(number) = number_of(store, item)? else { return Ok(None) };
    numbered(captures, track, (place.at, number))
}

/// Whether `own` holds packets, of the capture that those of `track` are of.
fn share_capture(store: &Store, own: TrackRef, track: TrackRef) -> Result<bool, StoreError> {
    Ok(is_frames(store, own)? && capture_of(store, own)? == capture_of(store, track)?)
}

/// The number in its capture of the packet `item`; `None` for one that is not there or is no packet.
fn number_of(store: &Store, item: ItemRef) -> Result<Option<FrameNumber>, StoreError> {
    let held = store.read_run(item.run)?;
    let reads = held.chain_of(item.track).event_reads(item.track)?;
    let found = reads.iter_items(item.ordinal..item.ordinal.saturating_add(1)).next().transpose()?;
    Ok(found.and_then(|found| Frame::from_ww_bytes(&found.payload).ok().map(|frame| frame.number)))
}

/// The packet of `track` with the number `number` among those at `at`.
fn numbered(captures: &Captures, track: TrackRef, (at, number): (SessionTime, FrameNumber)) -> Result<Option<ItemPlace>, CaptureError> {
    let Some(of_run) = captures.place_of(track.run)? else {
        return Ok(None);
    };
    let start = tick(at).0.saturating_sub(of_run.shift.0);
    let held = captures.store().read_run(track.run)?;
    let reads = held.chain_of(track.track).event_reads(track.track)?;
    let first = reads.lower_bound(start)?;
    for (nth, other) in (0..).zip(reads.iter_items(first..reads.end_ordinal())) {
        let other = other?;
        if other.start != start {
            break;
        }
        if Frame::from_ww_bytes(&other.payload).is_ok_and(|other| other.number == number) {
            return Ok(Some(ItemPlace { track, at, nth: Index::new(nth) }));
        }
    }
    Ok(None)
}

/// The capture that the packets of `track` were taken from: `track` itself where no packet lane made it.
fn capture_of(store: &Store, mut track: TrackRef) -> Result<TrackRef, StoreError> {
    for _ in 0..LANES_DEEP_MAX {
        match frames_of(store, track.run)? {
            Some(above) => track = above,
            None => break,
        }
    }
    Ok(track)
}
