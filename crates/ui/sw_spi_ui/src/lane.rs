//! The newest transfers of the bus's SPI lane, sent and watched: found through `capture.tracks` and read from the project's
//! store, away from the window's thread.
//!
//! Each look reads the end of the lane anew. An item that came late may move the ones after it, so nothing is kept from the
//! look before.

use sw_api::Caller;
use sw_api::sw_api_types::{SourceRefOwned, TrackRef};
use sw_api::sw_capture_api::{TRACKS_PAGE_MAX, TrackFilterOwned, TrackKind};
use sw_api::sw_items::spi::{SPI_LABEL, SpiTransferOwned};
use sw_capture::RunWithLate;
use sw_capture::eventfull_store::{JoinedReads, Store, StoreError};
use sw_commands::Commands;
use sw_panels::Failed;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen};
use ww_si::Count;
use ww_si::units::Item;

/// Most transfers shown; the older ones are on the timeline alone.
pub(crate) const TRANSFERS_MAX: Count<Item, u64> = Count::new(200);
/// Most pages of tracks one look lists.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop over pages
const TRACK_PAGES_MAX: usize = 32;

/// The end of the lane.
#[derive(Debug, Default)]
pub(crate) struct Lane {
    /// The newest transfers, by rising time.
    pub(crate) transfers: Vec<SpiTransferOwned>,
    /// Older ones were left out.
    pub(crate) is_cut: bool,
    /// Items that do not read as a transfer.
    pub(crate) unread: Count<Item, u64>,
}

impl Lane {
    /// How many more transfers fit.
    fn room(&self) -> Count<Item, u64> {
        Count::new(TRANSFERS_MAX.get().saturating_sub(self.transfers.len() as u64))
    }

    /// Takes the last items of `track`, which lies in `store`, as many as fit, those that came late in their place.
    fn take_track(&mut self, store: &Store, track: &TrackRef) -> Result<(), StoreError> {
        // a run that is still written has its newest items in memory alone
        match RunWithLate::open(store, track.run)?.events(track.track)? {
            Some(reads) => self.take(&reads),
            None => Ok(()),
        }
    }

    /// Takes the last items of `reads`, as many as fit.
    fn take(&mut self, reads: &JoinedReads<'_>) -> Result<(), StoreError> {
        let end = reads.end();
        let held = reads.first().unwrap_or(end);
        let first = end.saturating_sub(self.room().get()).max(held);
        self.is_cut |= first > 0;
        for item in reads.iter_items(first..end)? {
            match SpiTransferOwned::from_ww_bytes_owned(&item?.payload) {
                Ok(transfer) => self.transfers.push(transfer),
                Err(_) => self.unread = self.unread.saturating_add(Count::new(1)),
            }
        }
        Ok(())
    }
}

/// Reads the end of the lane of the bus `source` in the project in front.
pub(crate) async fn look(api: Caller, commands: Commands, source: SourceRefOwned) -> Result<Lane, Failed> {
    let captures = commands.captures();
    let tracks = tracks(&api, source).await?;
    let read = move || newest(captures.store(), &tracks).map_err(|error| error.to_string());
    commands.blocking("spi.lane", read).await?.map_err(Failed::new)
}

/// The SPI tracks of `source`, the oldest run first: a run has one.
async fn tracks(api: &Caller, source: SourceRefOwned) -> Result<Vec<TrackRef>, Failed> {
    let name = MaxLen::new(SPI_LABEL.to_owned()).map_err(|error| Failed::new(error.to_string()))?;
    let filter = TrackFilterOwned { tape: None, source: Some(source), name: Some(name) };
    let limit = u16::try_from(TRACKS_PAGE_MAX).unwrap_or(u16::MAX);
    let (mut found, mut after) = (Vec::new(), None);
    for _ in 0..TRACK_PAGES_MAX {
        let page = api.capture().tracks(&api.cx(), filter.clone(), after, limit).await?;
        for info in page.tracks.iter() {
            // what an analysis made of the lane has the same source
            if info.kind == TrackKind::Spans && info.computed_from.is_empty() {
                found.push(info.track);
            }
        }
        let Some(next) = page.next else { break };
        after = Some(next);
    }
    Ok(found)
}

/// The newest transfers of `tracks`, which lie in `store`.
fn newest(store: &Store, tracks: &[TrackRef]) -> Result<Lane, StoreError> {
    let mut lane = Lane::default();
    for track in tracks.iter().rev() {
        if lane.room().get() == 0 {
            lane.is_cut = true;
            break;
        }
        lane.take_track(store, track)?;
    }
    lane.transfers.sort_by_key(|transfer| transfer.start.get());
    Ok(lane)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_items::spi::{SPI_TRANSFER_PATH, SpiOrigin, SpiOutcomeOwned, SpiPart};
    use sw_late_testkit::{LateTrack, of_items};
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::Nanos;

    /// A transfer without a word at `start`.
    fn transfer(start: i64) -> Vec<u8> {
        let transfer = SpiTransferOwned {
            start: Nanos::new(start),
            end: Nanos::new(start),
            word: Count::new(8),
            origin: SpiOrigin::Monitor,
            part: SpiPart::Whole,
            outcome: SpiOutcomeOwned::Done,
            words: MaxLen::new(Vec::new()).expect("none"),
        };
        transfer.to_ww_bytes_owned().expect("a transfer encodes")
    }

    #[test]
    fn a_transfer_that_came_late_is_among_the_others() {
        let mut made = LateTrack::new(&of_items(SPI_TRANSFER_PATH));
        made.push(10, &transfer(10));
        made.push(30, &transfer(30));
        made.push_late(20, &transfer(20));
        made.push(40, &transfer(40));
        let track = TrackRef { run: made.run, track: made.track };
        let starts = |store: &Store| {
            let lane = newest(store, &[track]).expect("the lane reads");
            assert_eq!((lane.is_cut, lane.unread.get()), (false, 0));
            lane.transfers.iter().map(|transfer| transfer.start.get()).collect::<Vec<_>>()
        };
        assert_eq!(starts(made.captures.store()), [10, 20, 30, 40], "while the run is written");
        assert_eq!(starts(made.close().captures.store()), [10, 20, 30, 40], "after it closed");
    }
}
