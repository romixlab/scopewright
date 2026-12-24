//! The frames of some CAN buses, read in pieces and merged by time (CAN-3).

use crate::{OpenError, Opened, Origin, about};
use eventfull_export_host::api::{CanFlags, CanFramesOwned, DataOwned, LossKind, LossOwned, Place, ShapeOwned, TrackOwned};
use eventfull_export_host::{Source, SourceError};
use sw_api_types::TrackId;
use sw_can::{BUS_DIMENSION, FRAME_CRATE, FRAME_PATH};
use sw_capture::{Captures, LaneEntry, LanesReader, item_type};
use sw_session_api::FramesExportOwned;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
use ww_can_bus::{CanId, FrameKind, RxFrameOwned};
use ww_si::Count;
use ww_si::units::Event;
use ww_tape::TrackDefOwned;

/// Most frames of a block.
const BLOCK_FRAMES_MAX: Count<Event, u16> = Count::new(4096);
/// Why a track is no log of frames.
const NO_FRAMES: &str = "A log of frames needs the frames of a CAN bus.";
/// What a log does not tell.
const PARTIAL: &str = "Some of the span was not recorded on a bus, and the file does not say where.";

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
    let lanes = captures.lanes(&about::ids(&asked.tracks), span).map_err(OpenError::Lane)?;
    let title = format!("{} frames", buses.join(", "));
    let track = TrackOwned {
        name: buses.join(", "),
        source: origin.file.clone().unwrap_or_default(),
        clock: about::clock(captures),
        facts: about::facts(&buses, span, origin),
        shape: ShapeOwned::CanFrames { buses, frames: None },
    };
    Ok(Opened::of(title, Box::new(Frames { track, lanes })))
}

/// The frames of some buses, read in pieces.
struct Frames {
    track: TrackOwned,
    lanes: LanesReader,
}

impl Source for Frames {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        let mut block = no_frames();
        while block.ticks.len() < usize::from(BLOCK_FRAMES_MAX.get()) {
            let Some((bus, entry)) = self.lanes.next_entry()? else { break };
            // A log has only frames; that some are missing is told as a loss.
            let LaneEntry::Item(item) = entry else { continue };
            let received =
                RxFrameOwned::from_ww_bytes_owned(&item.payload).map_err(|e| format!("an item of the bus is no CAN frame: {e:?}"))?;
            push(&mut block, (item.span.start().0, u16::try_from(bus)?), &received)?;
        }
        Ok((!block.ticks.is_empty()).then_some(DataOwned::CanFrames(block)))
    }

    fn losses(&self) -> Vec<LossOwned> {
        let partial = LossOwned {
            place: Place::Track(0),
            kind: LossKind::NotHeld,
            text: PARTIAL.to_owned(),
        };
        if self.lanes.is_partial() { vec![partial] } else { Vec::new() }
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
        // The data of a long code is 8 bytes; the larger code on the wire says no more.
        FrameKind::Data | FrameKind::DataLongDlc { .. } => {}
        FrameKind::Remote { len: asked } => {
            flags.remote = true;
            len = asked.value();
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
