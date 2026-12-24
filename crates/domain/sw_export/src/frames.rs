//! The frames of some CAN buses, read in pieces and merged by time (CAN-3).
//!
//! A log has only frames, so a stretch nobody recorded looks as a quiet bus does. The track's facts name each stretch;
//! the lanes are read once for them before the first frame is given.

use crate::{OpenError, Opened, Origin, about};
use eventfull_export_host::api::{
    CanFlags, CanFramesOwned, DataOwned, FactOwned, LossKind, LossOwned, Place, ScalarOwned, ShapeOwned, TrackOwned,
};
use eventfull_export_host::{Source, SourceError};
use sw_api_types::TrackId;
use sw_can::{BUS_DIMENSION, FRAME_CRATE, FRAME_PATH};
use sw_capture::{Captures, LaneEntry, LanesReader, TickSpan, item_type};
use sw_session_api::FramesExportOwned;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, RxFrameOwned};
use ww_si::Count;
use ww_si::units::Event;
use ww_tape::TrackDefOwned;

/// Most frames of a block.
const BLOCK_FRAMES_MAX: Count<Event, u16> = Count::new(4096);
/// Most stretches not recorded that the facts name; the rest are counted.
const STRETCHES_MAX: Count<Event, u16> = Count::new(100);
/// Half of the clock's range: no recording ends there, one that goes on has no end.
const NO_END: i64 = i64::MAX / 2;
/// The largest length code of a classic frame that is its length; those above mean 8 too.
const CLASSIC_LEN_MAX: u8 = 8;
/// Why a track is no log of frames.
const NO_FRAMES: &str = "A log of frames needs the frames of a CAN bus.";
/// What the frames alone do not tell.
const PARTIAL: &str = "Some of the span was not recorded on a bus. The frames do not show it; only the facts of the export say where.";
/// What is lost of a length code above 8.
const LONG_CODES: &str = "Length codes of 9 to 15 of classic frames are given as 8, the length they mean.";

/// Why `track` is not exported as a log of frames; `None`: it can.
pub(crate) fn off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    (!about::is(captures, track, is_frames)).then_some(NO_FRAMES)
}

/// Whether the lanes `asked` names hold frames.
pub(crate) fn check(captures: &Captures, asked: &FramesExportOwned) -> Result<(), OpenError> {
    about::defs(captures, &asked.tracks, is_frames).map(|_| ())
}

/// Whether the items of a track are frames a log takes.
fn is_frames(def: &TrackDefOwned) -> bool {
    item_type(def) == Some((FRAME_CRATE, FRAME_PATH))
}

/// The frames `asked` names in `captures`, which come from `origin`; those that reach into the span included.
pub(crate) fn open(captures: &Captures, asked: &FramesExportOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let defs = about::defs(captures, &asked.tracks, is_frames)?;
    let buses: Vec<String> = defs
        .iter()
        .map(|def| about::dimension(def, BUS_DIMENSION).unwrap_or(&def.label).to_owned())
        .collect();
    let span = about::span(asked.span)?;
    let lanes = || captures.lanes(&about::ids(&asked.tracks), span).map_err(OpenError::Lane);
    let seen = Seen::of(lanes()?)?;
    let title = format!("{} frames", buses.join(", "));
    let track = TrackOwned {
        name: buses.join(", "),
        source: origin.file.clone().unwrap_or_default(),
        clock: about::clock(captures),
        facts: about::facts(&buses, span, origin).into_iter().chain(seen.facts(&buses)).collect(),
        shape: ShapeOwned::CanFrames { buses, frames: None },
    };
    Ok(Opened::of(title, Box::new(Frames { track, lanes: lanes()?, losses: seen.losses() })))
}

/// What the lanes hold that the frames given do not show.
#[derive(Default)]
struct Seen {
    /// The first stretches not recorded, each with the number of its bus, in order of time.
    stretches: Vec<(usize, TickSpan)>,
    /// How many more there are.
    more: Count<Event, u64>,
    /// Whether a classic frame has a length code above 8.
    long_codes: bool,
}

impl Seen {
    /// Reads `lanes` to their end.
    fn of(mut lanes: LanesReader) -> Result<Self, OpenError> {
        let mut seen = Self::default();
        while let Some((bus, entry)) = lanes.next_entry().map_err(OpenError::Store)? {
            match entry {
                LaneEntry::Missing(_) if seen.stretches.len() >= usize::from(STRETCHES_MAX.get()) => {
                    seen.more = Count::new(seen.more.get().saturating_add(1));
                }
                LaneEntry::Missing(span) => seen.stretches.push((bus, span)),
                // One that does not read ends the export when its block is made.
                LaneEntry::Item(item) if !seen.long_codes => {
                    let received = RxFrameOwned::from_ww_bytes_owned(&item.payload);
                    seen.long_codes = received.is_ok_and(|received| is_long(&received.frame.kind));
                }
                LaneEntry::Item(_) => {}
            }
        }
        Ok(seen)
    }

    /// Where nothing was recorded, on the bus of `buses` it is about.
    fn facts(&self, buses: &[String]) -> Vec<FactOwned> {
        let mut facts = Vec::new();
        for (bus, span) in &self.stretches {
            let bus = buses.get(*bus).map_or("", String::as_str);
            let (start, end) = (ScalarOwned::Time(span.start().0), span.end().0);
            if end > NO_END {
                facts.push(about::fact(&format!("Nothing recorded on {bus} after"), start));
            } else {
                facts.push(about::fact(&format!("Not recorded on {bus} from"), start));
                facts.push(about::fact(&format!("Not recorded on {bus} to"), ScalarOwned::Time(end)));
            }
        }
        if self.more.get() > 0 {
            facts.push(about::fact("More stretches not recorded", ScalarOwned::Int(self.more.get().into())));
        }
        facts
    }

    /// What is lost of the lanes.
    fn losses(&self) -> Vec<LossOwned> {
        let told = |text: &str| LossOwned {
            place: Place::Track(0),
            kind: LossKind::NotHeld,
            text: text.to_owned(),
        };
        let partial = (!self.stretches.is_empty()).then(|| told(PARTIAL));
        partial.into_iter().chain(self.long_codes.then(|| told(LONG_CODES))).collect()
    }
}

/// Whether the length code of a classic frame is above 8.
fn is_long(kind: &FrameKind) -> bool {
    match kind {
        FrameKind::DataLongDlc { .. } => true,
        FrameKind::Remote { len } => len.value() > CLASSIC_LEN_MAX,
        FrameKind::Data | FrameKind::Fd { .. } => false,
    }
}

/// The frames of some buses, read in pieces.
struct Frames {
    track: TrackOwned,
    lanes: LanesReader,
    losses: Vec<LossOwned>,
}

impl Source for Frames {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let mut block = no_frames();
        while block.ticks.len() < usize::from(BLOCK_FRAMES_MAX.get()) {
            let Some((bus, entry)) = self.lanes.next_entry()? else { break };
            // A log has only frames; the facts name the stretches without.
            let LaneEntry::Item(item) = entry else { continue };
            let received =
                RxFrameOwned::from_ww_bytes_owned(&item.payload).map_err(|e| format!("an item of the bus is no CAN frame: {e:?}"))?;
            push(&mut block, (item.span.start().0, u16::try_from(bus)?), &received)?;
        }
        Ok((!block.ticks.is_empty()).then_some(DataOwned::CanFrames(block)))
    }

    fn losses(&self) -> Vec<LossOwned> {
        self.losses.clone()
    }
}

/// A block without a frame.
const fn no_frames() -> CanFramesOwned {
    CanFramesOwned {
        ticks: Vec::new(),
        buses: Vec::new(),
        ids: Vec::new(),
        flags: Vec::new(),
        lens: Vec::new(),
        ends: Vec::new(),
        bytes: Vec::new(),
    }
}

/// Adds `received`, on its bus at its tick, to `block`.
fn push(block: &mut CanFramesOwned, (tick, bus): (i64, u16), received: &RxFrameOwned) -> Result<(), SourceError> {
    let frame = &received.frame;
    let (id, extended) = match frame.id {
        CanId::Standard(id) => (u32::from(id.value()), false),
        CanId::Extended(id) => (id.value(), true),
    };
    let mut flags = CanFlags {
        extended,
        remote: false,
        fd: false,
        rate_switch: false,
        error_state: false,
        sent: false,
    };
    let mut len = u8::try_from(frame.data.len())?;
    match frame.kind {
        // The data of a long code is 8 bytes; that the code was larger is told as a loss.
        FrameKind::Data | FrameKind::DataLongDlc { .. } => {}
        FrameKind::Remote { len: asked } => {
            flags.remote = true;
            len = asked.value().min(CLASSIC_LEN_MAX);
        }
        FrameKind::Fd { brs, esi } => {
            flags.fd = true;
            flags.rate_switch = brs;
            flags.error_state = esi;
        }
    }
    block.bytes.extend_from_slice(&frame.data);
    block.ticks.push(tick);
    block.buses.push(bus);
    block.ids.push(id);
    block.flags.push(flags);
    block.lens.push(len);
    block.ends.push(u32::try_from(block.bytes.len())?);
    Ok(())
}
