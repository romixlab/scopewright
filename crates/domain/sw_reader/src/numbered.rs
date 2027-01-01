//! The events of a track by their numbers, without those that came late.

use crate::TrackReader;
use crate::source::TrackItems;
use core::ops::Range;
use eventfull_store::{EventItem, StoreError};
use sw_capture::Tick;

/// An event by its number on its track, at its time on the track's own clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberedItem {
    /// Its number, as an [ItemRef](eventfull_core::ItemRef) has it.
    pub ordinal: u64,
    /// When it starts.
    pub start: Tick,
    /// Its flags.
    pub flags: u32,
    /// Its bytes.
    pub payload: Vec<u8>,
}

/// The numbers of the events of a track that did not come late.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ordinals {
    /// The number of the first one held: items dropped from memory are before it.
    pub first: u64,
    /// The number after the last one that keeps its number.
    pub stable: u64,
    /// The number after the last one.
    pub end: u64,
}

impl TrackReader<'_> {
    /// The numbers its events have; `None` for a series and for a bank of signals, whose samples and changes are no events.
    pub fn numbers(&self) -> Option<Ordinals> {
        match &self.track.main {
            Some(TrackItems::Events { reads, ends }) => {
                let end = reads.end_ordinal();
                Some(Ordinals {
                    first: reads.first_ordinal().unwrap_or(end),
                    stable: end.min(*ends),
                    end,
                })
            }
            Some(TrackItems::Series(_) | TrackItems::Bank(_)) => None,
            None => Some(Ordinals::default()),
        }
    }

    /// The events of these numbers, in their order, without those that came late.
    pub fn numbered(&self, ordinals: Range<u64>) -> impl Iterator<Item = Result<NumberedItem, StoreError>> + '_ {
        let reads = match &self.track.main {
            Some(TrackItems::Events { reads, .. }) => Some(reads.iter_items(ordinals)),
            Some(TrackItems::Series(_) | TrackItems::Bank(_)) | None => None,
        };
        reads.into_iter().flatten().map(|item| {
            let EventItem { ordinal, start, flags, payload, .. } = item?;
            Ok(NumberedItem { ordinal, start: Tick(start), flags, payload })
        })
    }

    /// When the event of the number `ordinal` starts, on the track's own clock; `None` where none of that number reads.
    pub fn start_of(&self, ordinal: u64) -> Option<Tick> {
        match &self.track.main {
            Some(TrackItems::Events { reads, .. }) => reads.start(ordinal).ok().flatten().map(Tick),
            Some(TrackItems::Series(_) | TrackItems::Bank(_)) | None => None,
        }
    }
}
