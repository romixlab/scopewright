//! The frames of some CAN buses, read in pieces and merged by time (CAN-3).
//!
//! A log has only frames, so a stretch nobody recorded looks as a quiet bus does. The track's facts name each stretch;
//! the lanes are read once for them before the first frame is given. A frame that comes to a run still recorded after
//! that is not given, so that the facts hold for every frame that is.

use crate::{OpenError, Opened, Origin, about};
use eventfull_export_host::api::{
    CanFlags, CanFramesOwned, DataOwned, FactOwned, LossKind, LossOwned, Place, ScalarOwned, ShapeOwned, TrackOwned,
};
use eventfull_export_host::{Source, SourceError};
use sw_api_types::TrackId;
use sw_can::{BUS_DIMENSION, FRAME_CRATE, FRAME_PATH};
use sw_capture::lane::{self, LaneEntry, LaneItem, LanesReader, item_type};
use sw_capture::{Captures, Tick, TickSpan};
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
const PARTIAL: &str =
    "Some of the span was not recorded on a bus. The frames do not show it; the facts say where, in a format that keeps them.";
/// What is lost of a frame's end.
const NO_ENDS: &str = "Only when a frame starts is given, not how long it took.";
/// What is lost of the filter that let a frame in.
const NO_FILTERS: &str = "Which filter of the controller let a frame in is not given.";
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
    let lanes = || lane::lanes(captures, &about::ids(&asked.tracks), span).map_err(OpenError::Lane);
    let seen = Seen::of(lanes()?, buses.len())?;
    let title = format!("{} frames", buses.join(", "));
    let track = TrackOwned {
        name: buses.join(", "),
        source: origin.file.clone().unwrap_or_default(),
        clock: about::clock(captures),
        facts: about::facts(&buses, span, origin).into_iter().chain(seen.facts(&buses)).collect(),
        shape: ShapeOwned::CanFrames { buses, frames: None },
    };
    Ok(Opened::of(title, Box::new(Frames { track, lanes: lanes()?, seen })))
}

/// What the lanes hold that the frames given do not show.
#[derive(Default)]
struct Seen {
    /// The first stretches not recorded, each with the number of its bus, in order of time.
    stretches: Vec<(usize, TickSpan)>,
    /// How many more there are.
    more: Count<Event, u64>,
    /// When the last frame of each bus starts.
    last: Vec<Option<Tick>>,
    /// Whether a frame has an end of its own.
    ends: bool,
    /// Whether a frame names the filter that let it in.
    filters: bool,
    /// Whether a classic frame has a length code above 8.
    long_codes: bool,
}

impl Seen {
    /// Reads `lanes`, one of each of `buses` buses, to their end.
    fn of(mut lanes: LanesReader, buses: usize) -> Result<Self, OpenError> {
        let mut seen = Self { last: vec![None; buses], ..Self::default() };
        while let Some((bus, entry)) = lanes.next_entry().map_err(OpenError::Store)? {
            match entry {
                LaneEntry::Missing(_) if seen.stretches.len() >= usize::from(STRETCHES_MAX.get()) => {
                    seen.more = Count::new(seen.more.get().saturating_add(1));
                }
                LaneEntry::Missing(span) => seen.stretches.push((bus, span)),
                LaneEntry::Item(item) => seen.item(bus, &item),
            }
        }
        Ok(seen)
    }

    /// Takes note of `item` on `bus`.
    fn item(&mut self, bus: usize, item: &LaneItem) {
        if let Some(last) = self.last.get_mut(bus) {
            *last = (*last).max(Some(item.span.start()));
        }
        self.ends |= !item.span.is_instant();
        // One that does not read ends the export when its block is made.
        if let Ok(received) = RxFrameOwned::from_ww_bytes_owned(&item.payload) {
            self.filters |= received.filter.is_some();
            self.long_codes |= is_long(&received.frame.kind);
        }
    }

    /// Whether a frame of `bus` that starts at `start` was there when the lanes were read for the facts.
    fn had(&self, bus: usize, start: Tick) -> bool {
        self.last.get(bus).is_some_and(|last| last.is_some_and(|last| start <= last))
    }

    /// Where nothing was recorded, on the bus of `buses` it is about.
    fn facts(&self, buses: &[String]) -> Vec<FactOwned> {
        let mut facts = Vec::new();
        for (bus, span) in &self.stretches {
            let bus = told_apart(buses, *bus);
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
        let others = [(self.ends, NO_ENDS), (self.filters, NO_FILTERS), (self.long_codes, LONG_CODES)];
        let others = others.into_iter().filter(|(lost, _)| *lost).map(|(_, text)| told(text));
        partial.into_iter().chain(others).collect()
    }
}

/// The name of the bus at `bus` of `buses`, with its number, counted from 1, where another has the same name.
fn told_apart(buses: &[String], bus: usize) -> String {
    let name = buses.get(bus).map_or("", String::as_str);
    if buses.iter().filter(|other| *other == name).count() > 1 {
        format!("{name} (bus {})", bus + 1)
    } else {
        name.to_owned()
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
    seen: Seen,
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
            if !self.seen.had(bus, item.span.start()) {
                continue;
            }
            let received =
                RxFrameOwned::from_ww_bytes_owned(&item.payload).map_err(|e| format!("an item of the bus is no CAN frame: {e:?}"))?;
            push(&mut block, (item.span.start().0, u16::try_from(bus)?), &received)?;
        }
        Ok((!block.ticks.is_empty()).then_some(DataOwned::CanFrames(block)))
    }

    fn losses(&self) -> Vec<LossOwned> {
        self.seen.losses()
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

#[cfg(test)]
mod tests {
    use super::{Seen, Tick, told_apart};

    #[test]
    fn a_frame_that_came_after_the_facts_is_not_given() {
        let seen = Seen { last: vec![Some(Tick(12)), None], ..Seen::default() };
        assert!(seen.had(0, Tick(3)) && seen.had(0, Tick(12)));
        assert!(!seen.had(0, Tick(13)), "it came while the lanes were read");
        assert!(!seen.had(1, Tick(3)), "the bus had no frame yet");
    }

    #[test]
    fn buses_of_one_name_have_their_number() {
        let buses = ["can0", "can1", "can0"].map(str::to_owned);
        assert_eq!([0, 1, 2].map(|bus| told_apart(&buses, bus)), ["can0 (bus 1)", "can1", "can0 (bus 3)"]);
    }
}
