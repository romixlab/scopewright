//! A camera's frames recorded onto a run as the camera sent them (CAM-4).
//!
//! [CameraTake] is one run of one camera: a packet track of [eventfull_packets], which is the lane, the mark of each frame beside it
//! ([FrameMark]: the driver's time and number, the arrival, the flags) and the events of the stream. A jump in the frames' numbers
//! is a gap on the packets, its count of frames in the events. The run counts nanoseconds of the time of day; [Shift] sets the
//! frames' times on it. How long before that the light was seen is the camera's delay, which nobody measured: at most about
//! [DELAY_MAX].
//!
//! The crate opens no camera and has no thread.

mod clock;
mod coded;
mod error;

pub use clock::{DELAY_MAX, Shift};
pub use coded::Codec;
pub use error::CameraTakeError;

use eventfull_camera_in::{CRATE, EventOwned, FrameMark, SNAPSHOT_API_HASH, SNAPSHOT_BUNDLE, SourceOwned, VERSION};
use eventfull_core::{RunRecordOwned, ShownHint, StreamParamsOwned, TypeRefOwned, TypedItemOwned};
use eventfull_packets::{KEYS, PACKETS, PacketIn, PacketTrackDefs, PacketTrackSpec, PacketWriter};
use sw_capture::eventfull_store::EventsWriter;
use sw_capture::{Capture, CaptureError, Captures, Clock, ClockKey, EventsTrack, RunId, Tick, TickSpan, TrackHints};
use sw_items::ItemCrate;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
use ww_si::units::Item;
use ww_si::{Count, Nanos};
use ww_tape::Segment;

/// The first segment of the key of a camera's packet track.
const KEY: &str = "camera";
/// The dimension that tells one camera's tracks from another's.
pub const CAMERA_DIMENSION: &str = "camera";
/// The path of the type of a frame's mark in its crate.
pub const MARK_PATH: &str = "FrameMark";
/// The path of the type of an event in its crate.
pub const EVENT_PATH: &str = "Event";
/// The path of the type of what the run keeps of the camera in its crate.
pub const SOURCE_PATH: &str = "Source";

/// How long a frame is on where the camera does not say its rate.
const FRAME: Nanos<i64> = Nanos::new(33_333_333);
/// How often what was written is made final: a program that dies loses no more than about this, and what the disk holds back.
const SEAL_EVERY: Nanos<i64> = Nanos::new(1_000_000_000);

/// The types of the marks and the events, which the run carries.
const TYPES: ItemCrate = ItemCrate {
    version: CRATE,
    wire: VERSION,
    hash: &SNAPSHOT_API_HASH,
    bundle: SNAPSHOT_BUNDLE,
};

/// Where the run of a take goes.
#[derive(Clone, Copy)]
pub struct Onto<'a> {
    /// The captures it goes into.
    pub captures: &'a Captures,
    /// What tells it from the other runs.
    pub nonce: u64,
    /// The clock it counts on: nanoseconds of the time of day.
    pub clock: ClockKey,
    /// The camera's name, which its lane has.
    pub name: &'a str,
    /// What tells the camera from others: later takes of it go onto the same lane.
    pub role: &'a str,
}

/// What a take counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// The frames written.
    pub frames: Count<Item, u64>,
    /// The frames that did not come, that found no room or were refused.
    pub lost: Count<Item, u64>,
    /// More were lost, and nobody knows how many.
    pub is_loss_unknown: bool,
}

impl Tally {
    /// Counts what `event` says of frames; whether some are missing before the next one.
    pub fn hear(&mut self, event: &EventOwned) -> bool {
        let more = match event {
            EventOwned::Lost { frames: Some(frames), .. } | EventOwned::Dropped { frames, .. } => frames.get(),
            EventOwned::Lost { frames: None, .. } => {
                self.is_loss_unknown = true;
                return true;
            }
            EventOwned::Refused { .. } => 1,
            _ => return false,
        };
        self.lost = Count::new(self.lost.get().saturating_add(more));
        true
    }
}

/// A take that ended.
#[derive(Clone, Copy, Debug)]
pub struct Finished {
    /// Its run.
    pub run: RunId,
    /// From its first frame to the end of its last, by the time of day.
    pub span: TickSpan,
}

/// One run of a camera's frames as it is written.
pub struct CameraTake {
    capture: Capture,
    packets: PacketWriter,
    marks: EventsWriter,
    events: EventsWriter,
    clock: Clock,
    codec: Codec,
    params: StreamParamsOwned,
    shift: Shift,
    /// How long a frame is on.
    lasts: Nanos<i64>,
    /// Where the run starts.
    begins: Tick,
    /// Where the first frame starts.
    first: Option<Tick>,
    /// Where the last one starts.
    last: Option<Tick>,
    /// Where what was written was made final last.
    sealed: Tick,
}

impl CameraTake {
    /// Begins the run of the camera `source` at `onto` with the frame of `first`, not written yet, its frames set on the time of day
    /// by `shift`.
    ///
    /// # Errors
    ///
    /// The camera sends raw pictures, or the store refuses the run.
    pub fn begin(onto: Onto<'_>, source: &SourceOwned, (shift, first): (Shift, &FrameMark)) -> Result<Self, CameraTakeError> {
        let begins = shift.tick(first.time()).ok_or(CameraTakeError::Time)?;
        let format = &source.stream.format;
        let codec = Codec::of(format.pixels).ok_or(CameraTakeError::Raw)?;
        let kept = TypedItemOwned { ty: source_type(), value: source.to_ww_bytes_owned()? };
        let mut capture = onto.captures.begin_file(onto.nonce, onto.clock, Some(kept))?;
        capture.carry(&TYPES)?;
        let packets = packet_track(&mut capture, onto)?;
        let marks = beside(&mut capture, onto, ("frames", MARK_PATH))?;
        let events = beside(&mut capture, onto, ("events", EVENT_PATH))?;
        let lasts = format.interval.and_then(|interval| i64::try_from(interval.nanos().get()).ok());
        Ok(Self {
            capture,
            packets,
            marks,
            events,
            clock: Captures::clock_of_file(onto.clock)?,
            codec,
            params: codec.params(format),
            shift,
            lasts: lasts.map_or(FRAME, Nanos::new),
            begins,
            first: None,
            last: None,
            sealed: begins,
        })
    }

    /// The run.
    pub fn run(&self) -> RunId {
        self.capture.id()
    }

    /// Writes the frame `bytes` with its `mark`. One whose time is not after that of the frame before stands right after it, as
    /// a packet track goes one way; its mark keeps the driver's time.
    ///
    /// # Errors
    ///
    /// The store refuses it, or its time cannot be.
    pub fn frame(&mut self, mark: &FrameMark, bytes: &[u8]) -> Result<(), CameraTakeError> {
        let told = self.shift.tick(mark.time()).ok_or(CameraTakeError::Time)?;
        let after = self.last.map(|last| Tick(last.0.saturating_add(1)));
        let at = after.map_or(told, |after| told.max(after));
        let frame_type = self.codec.frame_type(bytes);
        self.packets.push(&PacketIn {
            params: &self.params,
            origin_ns: 0,
            pts: Some(at.0),
            dts: Some(at.0),
            duration: self.lasts.get(),
            decode_at: Some(at),
            frame: Some(at),
            keyframe: frame_type == eventfull_core::FrameType::Idr,
            frame_type,
            side_data: Vec::new(),
            data: bytes,
        })?;
        self.marks.push(at, at, 0, &mark.to_ww_bytes_owned()?)?;
        self.first.get_or_insert(at);
        self.last = Some(at);
        self.settle(at)
    }

    /// Writes what happened to the stream, at the last frame or, before one, at its own time. Frames `is_missing` before the
    /// next one are a gap on the lane.
    ///
    /// # Errors
    ///
    /// The store refuses it.
    pub fn event(&mut self, event: &EventOwned, is_missing: bool) -> Result<(), CameraTakeError> {
        let own = match event {
            EventOwned::Started { at } => self.shift.tick(*at),
            _ => None,
        };
        let at = self.last.or(own).unwrap_or(self.begins);
        self.events.push(at, at, 0, &event.to_ww_bytes_owned()?)?;
        if is_missing {
            self.packets.gap();
        }
        Ok(())
    }

    /// Makes what was written final when that is due at `at`, and says that the run is written up to there.
    fn settle(&mut self, at: Tick) -> Result<(), CameraTakeError> {
        let (writer, _) = self.capture.writer();
        writer.cover_to(&self.clock, at);
        writer.tick()?;
        if at.0.saturating_sub(self.sealed.0) >= SEAL_EVERY.get() {
            self.sealed = at;
            self.packets.seal()?;
            self.marks.seal()?;
            self.events.seal()?;
        }
        Ok(())
    }

    /// Closes the run. `None` where no frame came: it holds nothing to put on a tape.
    ///
    /// # Errors
    ///
    /// The store cannot seal what the run held.
    pub fn finish(mut self) -> Result<Option<Finished>, CameraTakeError> {
        let run = self.run();
        self.packets.finish()?;
        self.marks.seal()?;
        self.events.seal()?;
        // the run closes once no writer of its tracks is held
        drop((self.packets, self.marks, self.events));
        self.capture.close()?;
        let end = self.last.map(|last| Tick(last.0.saturating_add(self.lasts.get())));
        let span = self.first.zip(end).and_then(|(first, end)| TickSpan::new(first, end));
        Ok(span.map(|span| Finished { run, span }))
    }
}

/// The type of what the run keeps of its camera.
fn source_type() -> TypeRefOwned {
    TypeRefOwned {
        bundle: SNAPSHOT_API_HASH.to_vec(),
        krate: CRATE.make_owned(),
        path: SOURCE_PATH.to_owned(),
        wire: Some(VERSION),
    }
}

/// The packet track of the camera of `onto` and its keys: the lane, and what a seek reads.
fn packet_track(capture: &mut Capture, onto: Onto<'_>) -> Result<PacketWriter, CameraTakeError> {
    let run = capture.id();
    let (writer, clock) = capture.writer();
    let number = writer.next_track_number()?;
    let defs = PacketTrackDefs::new(&PacketTrackSpec {
        number,
        keys_number: Some(number.saturating_add(1)),
        clock: clock.get(),
        key: sw_capture::track_key(&[Segment::Name(KEY), Segment::Name(onto.role)]),
        label: onto.name.to_owned(),
        dimensions: Vec::new(),
    });
    writer.hint(defs.packets_id(), TrackHints::default())?;
    let packets = writer.add_events_track_with(&defs.packets, PACKETS)?;
    let keys = match (&defs.keys, defs.keys_id()) {
        (Some(def), Some(id)) => {
            writer.hint(id, hidden())?;
            Some(writer.add_events_track_with(def, KEYS)?)
        }
        _ => None,
    };
    Ok(PacketWriter::new(run, packets, keys))
}

/// What the camera is called that the run of `record` was recorded from; `None` for a run that is no recording of one.
pub fn camera_of(record: &RunRecordOwned) -> Option<String> {
    let kept = record.application.as_ref()?;
    if kept.ty.krate.crate_id != CRATE.crate_id || kept.ty.path != SOURCE_PATH {
        return None;
    }
    Some(SourceOwned::from_ww_bytes_owned(&kept.value).ok()?.camera.name)
}

/// A track of instants beside the packets, its items of the type at `path`: it serves a reader of the run, not a person at the
/// timeline.
fn beside(capture: &mut Capture, onto: Onto<'_>, (what, path): (&str, &'static str)) -> Result<EventsWriter, CaptureError> {
    let label = format!("{}.{what}", onto.name);
    let shape = EventsTrack {
        label: &label,
        dimensions: &[(CAMERA_DIMENSION, onto.role)],
        item_crate: CRATE,
        item_path: path,
        item_wire: VERSION,
        spans: false,
    };
    capture.add_events(&shape, hidden()).map(|(_, writer)| writer)
}

/// How a track lies that is no lane.
fn hidden() -> TrackHints {
    TrackHints { shown: ShownHint::Hidden, ..TrackHints::default() }
}
