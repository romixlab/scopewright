//! The runs of the live store: one per API, as a track's definition names the API its values are decoded by.

use crate::own::Described;
use crate::{LIVE_TRACKS_MAX, LiveError, LiveItem};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_capture::eventfull_store::{EventsWriter, LaneTrack};
use sw_capture::{Capture, CaptureError, Captures, RunId, Tick};
use sw_device_capture::DeviceSource;
use sw_devices::DeviceStream;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// The nonce of the first run. Lower ones are for what a test writes beside.
const NONCE_FIRST: u64 = 16;
/// Most items one run has tracks of over its life; the next item begins another run of the same API.
const RUN_ITEMS_MAX: Count<Item, u16> = Count::new(1024);

/// An item a run has a track of.
#[derive(Debug, Clone, Copy)]
struct Known {
    /// Its place among the items of the run.
    index: Index<Item, u32>,
    /// Up to where its value was known when its track ended last.
    last: Option<Tick>,
}

/// One run: the tracks of the items of one API.
struct Run {
    hash: Arc<[u8]>,
    capture: Capture,
    known: BTreeMap<LiveItem, Known>,
}

/// A track just opened, or opened again.
pub(crate) struct Opened {
    pub lane: LaneTrack,
    pub writer: EventsWriter,
    /// Up to where its value was known before; `None` for a new track.
    pub last: Option<Tick>,
}

/// The runs of a store, at most [LIVE_TRACKS_MAX].
pub(crate) struct Runs {
    captures: Captures,
    runs: Vec<Run>,
    nonce: u64,
}

impl Runs {
    pub(crate) fn new(captures: Captures) -> Self {
        Self { captures, runs: Vec::new(), nonce: NONCE_FIRST }
    }

    /// The track of `item`, whose values the property `stream` gives for its place in the run, in the API `described`.
    /// The runs with a track in `used` stay.
    pub(crate) fn open(
        &mut self,
        (item, described): (&LiveItem, &Described),
        stream: impl FnOnce(Index<Item, u32>) -> DeviceStream,
        used: &BTreeSet<RunId>,
    ) -> Result<Opened, LiveError> {
        let run = self.run_for(item, described, used)?;
        let new = Known {
            index: Index::new(u32::try_from(run.known.len()).expect("a run has at most RUN_ITEMS_MAX items")),
            last: None,
        };
        let known = run.known.get(item).copied().unwrap_or(new);
        let source = DeviceSource {
            role: item.role.clone(),
            api: Arc::clone(&described.api),
            hash: described.hash.to_vec(),
            stream: stream(known.index),
            extent: None,
            module: None,
            origin: None,
        };
        let (track, writer) = run.capture.add_device(&source)?;
        run.known.insert(item.clone(), known);
        Ok(Opened {
            lane: LaneTrack::of(track).pinned(run.capture.id()),
            writer,
            last: known.last,
        })
    }

    /// Tells the readers that the track `lane` is written up to `to`, and nothing of the others of its run: they may be of
    /// other devices.
    pub(crate) fn cover(&mut self, lane: LaneTrack, to: Tick) {
        if let Some(run) = self.runs.iter_mut().find(|run| Some(run.capture.id()) == lane.run) {
            run.capture.writer().0.cover_track_to(lane.track, to);
        }
    }

    /// The track `lane` of `item` ended, its value known up to `last`.
    pub(crate) fn ended(&mut self, item: &LiveItem, lane: LaneTrack, last: Option<Tick>) {
        let run = self.runs.iter_mut().find(|run| Some(run.capture.id()) == lane.run);
        if let Some(known) = run.and_then(|run| run.known.get_mut(item)) {
            known.last = last;
        }
    }

    /// The run a track of `item` in the API `described` belongs to: the one it had before, one with room, or a new one.
    fn run_for(&mut self, item: &LiveItem, described: &Described, used: &BTreeSet<RunId>) -> Result<&mut Run, CaptureError> {
        let same = |run: &Run| run.hash == described.hash;
        let had = self.runs.iter().position(|run| same(run) && run.known.contains_key(item));
        let room = || self.runs.iter().position(|run| same(run) && run.known.len() < usize::from(RUN_ITEMS_MAX.get()));
        let at = match had.or_else(room) {
            Some(at) => at,
            None => self.begin(described, used)?,
        };
        Ok(self.runs.get_mut(at).expect("found among the runs, or just begun"))
    }

    /// Begins a run for the API `described`; where it is.
    fn begin(&mut self, described: &Described, used: &BTreeSet<RunId>) -> Result<usize, CaptureError> {
        if self.runs.len() >= usize::from(LIVE_TRACKS_MAX.get())
            && let Some(at) = self.runs.iter().position(|run| !used.contains(&run.capture.id()))
        {
            // the store forgets its values as it does all old ones
            self.runs.remove(at).capture.close()?;
        }
        let capture = self.captures.begin(self.nonce)?;
        self.nonce = self.nonce.saturating_add(1);
        self.runs.push(Run {
            hash: Arc::clone(&described.hash),
            capture,
            known: BTreeMap::new(),
        });
        Ok(self.runs.len().saturating_sub(1))
    }
}
