//! The frames of a recorded track (CAN-5): a log read from a file, or what a device's bus left. They are read from the
//! project's store a step at a time, away from the window's thread, into a table like that of a bus. A track that is still
//! written is read on as it grows. The table takes frames in order alone: one that came late before what was read has the track
//! read again from its start.

use egui::{Context, Ui};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use sw_api::sw_api_types::{SourceRefOwned, TrackRef};
use sw_api::sw_session_api::ChangeKind;
use sw_can::bench::BusFile;
use sw_can::table::{Came, FrameTable};
use sw_capture::eventfull_store::{JoinedReads, LateSeen, Store, StoreError};
use sw_capture::{Captures, RunWithLate};
use sw_commands::Commands;
use sw_decode::Source;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_can_bus::RxFrameOwned;
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// Most frames read in one step; the table shows what came after each.
const STEP_MAX: Count<Item, u64> = Count::new(131_072);
/// How long after a read that failed it is tried again.
const AGAIN: Millis<u32> = Millis::new(1_000);

/// Why nothing is sent from the panel of a recorded track, and no timer runs there.
pub(crate) const NO_BUS: &str = "These frames are recorded: this panel has no bus to send on. Open the bus of a device from Devices";
/// Why the table of a recorded track is not cleared.
pub(crate) const NO_CLEAR: &str = "The table shows every frame of the recorded track: there is nothing to begin anew";
/// Why the file of the bus is not read yet.
const NOT_READ: &str = "The track is not read yet";
/// Why no decoder reads the track, and the project keeps nothing for it.
const NO_SOURCE: &str = "The track names neither the file nor the device it came from, so no DBC file can be used on it";
/// Why nothing is changed in another project than the one in front.
const NOT_IN_FRONT: &str = "The track is in another project: bring that one to the front first";

/// How far a track is read.
#[derive(Default)]
struct Cursor {
    /// The place of the next item.
    next: u64,
    /// When the first frame started, on the track's clock.
    first: Option<i64>,
    /// When the last frame read started.
    last: Option<i64>,
    /// The late frames as they were at the last step.
    seen: LateSeen,
    table: FrameTable,
    /// The table as the panel shows it.
    shown: Arc<FrameTable>,
    /// The track is read again: the table of before is shown until that is done.
    is_again: bool,
}

impl Cursor {
    /// Goes back to the start of the track when a late frame came before the last one read.
    fn look_back(&mut self, reads: &JoinedReads<'_>) {
        let changed = self.seen.changed_tick(reads);
        if changed.zip(self.last).is_some_and(|(changed, last)| changed <= last) {
            *self = Self {
                seen: self.seen,
                shown: Arc::clone(&self.shown),
                is_again: true,
                ..Self::default()
            };
        }
    }

    /// Takes the items of `reads` from where it stands, before the place `end`, a step at most. True when none is left.
    fn take(&mut self, reads: &JoinedReads<'_>, end: u64) -> Result<bool, StoreError> {
        self.look_back(reads);
        let held = reads.first().unwrap_or(end).min(end);
        if held > self.next {
            // what went before the first look is told by nobody: the track holds no more of it
            if self.first.is_some() {
                self.table.lost(Count::new(held - self.next));
            }
            self.next = held;
        }
        let until = end.min(self.next.saturating_add(STEP_MAX.get()));
        if until <= self.next {
            return Ok(true);
        }
        for item in reads.iter_items(self.next..until)? {
            let item = item?;
            self.next = item.ordinal.saturating_add(1);
            self.last = Some(item.start);
            let first = *self.first.get_or_insert(item.start);
            match RxFrameOwned::from_ww_bytes_owned(&item.payload) {
                Ok(received) => self.table.push(Came {
                    at: Some(Nanos::new(item.start.saturating_sub(first))),
                    frame: received.frame,
                }),
                // a frame that does not read is one that is missing here
                Err(_) => self.table.lost(Count::new(1)),
            }
        }
        self.next = self.next.max(until);
        let is_end = until >= end;
        if is_end || !self.is_again {
            self.shown = Arc::new(self.table.clone());
            self.is_again = false;
        }
        Ok(is_end)
    }
}

/// What a step gave.
struct Step {
    table: Arc<FrameTable>,
    /// What the track is for a decoder; `None` when it names no device and no file.
    source: Option<Source>,
    /// Whether all the track holds is read.
    is_end: bool,
}

/// Reads the next step of `track` in the store of `captures` from where `cursor` stands.
fn step(captures: &Captures, track: TrackRef, cursor: &Mutex<Cursor>) -> Result<Step, String> {
    let text = |error: StoreError| error.to_string();
    if !sw_jobs::can::is_frames(captures.store(), track).map_err(text)? {
        return Err("the track holds no CAN frames".to_owned());
    }
    let source = sw_decode::source_of_track(captures, track.run, track.track).map_err(|error| error.to_string())?;
    let mut cursor = cursor.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(Step {
        is_end: read_on(captures.store(), track, &mut cursor).map_err(text)?,
        table: Arc::clone(&cursor.shown),
        source,
    })
}

/// Moves `cursor` a step on in `track` of `store`. True when it has all that the track holds.
fn read_on(store: &Store, track: TrackRef, cursor: &mut Cursor) -> Result<bool, StoreError> {
    let run = RunWithLate::open(store, track.run)?;
    let Some(reads) = run.events(track.track)? else { return Ok(true) };
    // items still open may take another place: they are read once they are final
    let end = run.settled_end(track.track, &reads)?;
    cursor.take(&reads, end)
}

/// The frames of a recorded track, and what the track is.
pub(crate) struct Recorded {
    commands: Commands,
    captures: Captures,
    track: TrackRef,
    feed: Feed<Step, Failed, Changes>,
    cursor: Arc<Mutex<Cursor>>,
    table: Arc<FrameTable>,
    /// What the track is for a decoder; `None` until it was read.
    source: Option<Option<Source>>,
    is_read: bool,
    trouble: Option<String>,
}

impl Recorded {
    /// The frames of `track` in the store of `captures`, one of the projects of `commands`; `api` tells of its changes.
    pub(crate) fn new(api: Api, (commands, captures): (Commands, Captures), track: TrackRef) -> Self {
        Self {
            commands,
            captures,
            track,
            feed: sw_panels::following(api, |kind| matches!(kind, ChangeKind::Items { .. } | ChangeKind::Tapes | ChangeKind::Gap)),
            cursor: Arc::default(),
            table: Arc::default(),
            source: None,
            is_read: false,
            trouble: None,
        }
    }

    /// The track.
    pub(crate) const fn track(&self) -> TrackRef {
        self.track
    }

    /// The frames read so far.
    pub(crate) fn table(&self) -> &FrameTable {
        &self.table
    }

    /// Takes the step that came and starts the next one.
    pub(crate) fn logic(&mut self, ctx: &Context, api: &Api) {
        let (commands, captures, track, cursor) = (self.commands.clone(), self.captures.clone(), self.track, Arc::clone(&self.cursor));
        let read = move |_api| {
            let (commands, captures, cursor) = (commands.clone(), captures.clone(), Arc::clone(&cursor));
            async move {
                let step = commands.blocking("can.recorded", move || step(&captures, track, &cursor)).await?;
                step.map_err(Failed::new)
            }
        };
        for step in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("can.recorded"), read)).into_iter().flatten() {
            self.trouble = None;
            self.table = step.table;
            self.source = Some(step.source);
            self.is_read = step.is_end;
            if !step.is_end {
                self.feed.read_within(ctx, Duration::ZERO);
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.feed, ctx, AGAIN) {
            self.trouble = Some(why);
        }
    }

    /// Whether the project of the track is the one that the panel's commands go to.
    fn is_in_front(&self) -> bool {
        Arc::ptr_eq(self.captures.store(), self.commands.captures().store())
    }

    /// The path of the file in which the project keeps what is chosen for the track, or why nothing is kept now.
    pub(crate) fn file(&self) -> Result<String, &'static str> {
        let source = self.source.as_ref().ok_or(NOT_READ)?.as_ref().ok_or(NO_SOURCE)?;
        if !self.is_in_front() {
            return Err(NOT_IN_FRONT);
        }
        Ok(BusFile::path_of_recorded((source.role.as_str(), source.path.as_str())))
    }

    /// Whether a file can never be used on the track.
    pub(crate) fn is_without_source(&self) -> bool {
        matches!(self.source, Some(None))
    }

    /// The track as the decoder of a DBC file reads it.
    pub(crate) fn source(&self) -> Result<SourceRefOwned, String> {
        let source = self.source.as_ref().ok_or(NOT_READ)?.as_ref().ok_or(NO_SOURCE)?;
        sw_panels::bus_source(&source.role, &source.path)
    }

    /// What the track is called: `drive.log can0`; `None` before it was read, and without a source.
    pub(crate) fn title(&self) -> Option<String> {
        let source = self.source.as_ref()?.as_ref()?;
        Some(format!("{} {}", source.role, source.path))
    }

    /// What the table says while it is empty.
    pub(crate) const fn empty(&self) -> &'static str {
        if self.is_read {
            "The track has no frame."
        } else {
            "The track is being read\u{2026}"
        }
    }

    /// Draws what the track is and how far it is read, in place of the state of a bus.
    pub(crate) fn ui(&self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let title = self.title().unwrap_or_else(|| "A track of CAN frames".to_owned());
            let title = ui.label(title);
            Tip::new("Recorded track")
                .text("The file or the device the frames came from, and the bus")
                .show(title);
            if !self.is_read {
                ui.muted_label("Reading\u{2026}");
            }
            let state = ui.muted_label("The state of the bus is not recorded");
            Tip::new("State of the bus")
                .text("The state, the error counters and the bit rate are told by a connected device: open its bus from Devices")
                .show(state);
        });
        if let Some(why) = &self.trouble {
            props::notice(ui, Tone::Warn, format!("Frames may be missing: {why}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_can::table::Entry;
    use sw_late_testkit::{LateTrack, of_items};
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_can_bus::CanId;

    /// A received frame with the one byte `data`.
    fn frame(data: u8) -> Vec<u8> {
        let frame = sw_can::data_frame(CanId::standard(0x100).expect("11 bits"), &[data]).expect("a frame");
        RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes")
    }

    /// The time and the byte of each frame `cursor` shows, once it read all of `made`.
    fn shown(made: &LateTrack, cursor: &mut Cursor) -> Vec<(i64, u8)> {
        let track = TrackRef { run: made.run, track: made.track };
        while !read_on(made.captures.store(), track, cursor).expect("the track reads") {}
        let frames = cursor.shown.recent().map(|entry| match entry {
            Entry::Frame(came) => (came.at.expect("a time").get(), came.frame.data[0]),
            Entry::Lost(count) => panic!("{count:?} are lost"),
        });
        frames.collect()
    }

    #[test]
    fn a_frame_that_came_late_stands_in_its_place() {
        let mut made = LateTrack::new(&of_items("RxFrame"));
        for (at, data) in [(10, 1), (30, 3), (40, 4)] {
            made.push(at, &frame(data));
        }
        made.push_late(20, &frame(2));
        let mut cursor = Cursor::default();
        assert_eq!(shown(&made, &mut cursor), [(0, 1), (10, 2), (20, 3), (30, 4)]);
        made.push_late(35, &frame(9));
        assert_eq!(shown(&made, &mut cursor), [(0, 1), (10, 2), (20, 3), (25, 9), (30, 4)], "read again, none twice");
        made.push(50, &frame(5));
        made.push_late(45, &frame(6));
        let all = [(0, 1), (10, 2), (20, 3), (25, 9), (30, 4), (35, 6), (40, 5)];
        assert_eq!(shown(&made, &mut cursor), all);
    }
}
