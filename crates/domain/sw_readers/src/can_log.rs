//! The reader of CAN logs (CAN-8): the text of candump, Vector's ASC, and captures of CAN frames as pcapng or pcap.
//!
//! A log is one recording with a track of frames for each bus, as a device's bus has it, so a DBC file attaches to it. The
//! errors on a bus and the states of its controller have a track each where the log tells of them.
//!
//! The file is read twice in pieces: first for its buses, then for their items. The items of a track are in the order of
//! their times: one that lies behind a later one of its track stands where that one does, and is counted.

mod source;

use eventfull_reader_module::api::{
    DateTime, FileHeadOwned, FoundClockOwned, FoundOwned, FoundTrackOwned, LeftOutOwned, ReaderInfoOwned, RecordingOwned, RequestOwned,
    RestOwned, StartOwned, Sure,
};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, name, sentence};
use eventfull_reader_module::{BundleOwned, Desk, EventItems, Module, Reader, Recording, Result as ReadResult, Work, unfit};
use eventfull_time::{ClockDefOwned, ClockKey, ClockOrigin, Rate, Tick};
use shrink_wrap::prelude::*;
use source::{Format, Source};
use std::collections::BTreeMap;
use sw_api_types::ROLE_MAX;
use sw_can::health::BUS_ERROR_PATH;
use sw_can::log::{BUS_NAME_MAX, Event, Logged};
use sw_can::{BUS_DIMENSION, FRAME_LABEL, FRAME_PATH, frame_track};
use sw_items::i2c::DEVICE_DIMENSION;
use sw_items::tape::is_date;
use sw_pcap::share_read;
use sw_sound_files::written::Written;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{BusError, FULL_VERSION, RxFrame, RxFrameOwned, Status, WIRE};
use ww_self::hash::api_hash;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};
use ww_tape::{
    ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, Magnitude, MagnitudeOf, Segment, TrackDefOwned, TrackKindOwned, TrackNum,
    TrackRepeat, TypeRefOwned, track_key,
};

/// The id of the reader.
pub const CAN_LOG: &str = "can-log";
/// The extensions of the logs that are text, in lower case. A capture of CAN frames ends as any other one does:
/// [is_can_log] tells them apart.
pub const CAN_LOG_EXTENSIONS: &[&str] = &["log", "asc"];

/// Most tracks of a log. What the buses past them hold is counted as left out.
const TRACKS_MAX: usize = 256;
/// Bytes of items of a track that are written at once.
const PIECE: usize = 64 << 10;
/// The clock of the log.
const CLOCK: ClockNum = ClockNum::new(1);
/// Its ticks in a second.
const PER_SECOND: u64 = 1_000_000_000;
/// The root of the keys of a session's tracks, as `sw_capture` has it: a track gets the key it has in a session.
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;
/// What the times of a log with dates are known to: candump writes microseconds.
const KNOWN_TO: Nanos<u64> = Nanos::new(1_000);

/// The bundle of [LogItems], with every type they reach defined in it, those of other crates too: whoever reads the items
/// needs no other.
const BUNDLE: &[u8] = ww_api::type_bundle!(crate::can_log::LogItems);

/// An item of each track a log can have. It is what [BUNDLE] is made from, and no value of it is written.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct LogItems<'i> {
    /// Of the frames.
    pub frame: RxFrame<'i>,
    /// Of the errors.
    pub error: BusError,
    /// Of the states.
    pub status: Status,
}

/// `module` with the reader of CAN logs.
pub(crate) fn add(module: Module) -> Module {
    module.reader(CanLog)
}

/// Whether a file that begins with `head` is a CAN log: a text of a known format, or a capture whose interfaces all give
/// CAN frames.
#[must_use]
pub fn is_can_log(head: &[u8]) -> bool {
    Format::of(head).is_some()
}

/// Reads CAN logs.
struct CanLog;

impl Reader for CanLog {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: CAN_LOG.to_owned(),
            label: "CAN log".to_owned(),
            about: "Reads the logs of candump, Vector's ASC and captures of CAN frames, a track for each bus.".to_owned(),
            extensions: CAN_LOG_EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            // text has none, and those of a capture say nothing of CAN
            signatures: vec![],
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let format = Format::of(&file.head)?;
        Some((Sure::Sure, format.reason().to_owned()))
    }

    fn read(&self, request: RequestOwned, desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(read(request, desk))
    }
}

async fn read(request: RequestOwned, mut desk: Desk) -> ReadResult<RestOwned> {
    let size = Bytes::new(desk.size());
    let head = desk.bytes(0, size.get().min(source::HEAD.get())).await?;
    let format = Format::of(&head).ok_or_else(|| unfit(Place::All, "The file does not begin as a CAN log does."))?;
    drop(head);
    let mut source = Source::new(format, size);
    let mut lanes = Lanes::new();
    let mut first = None;
    while let Some(part) = source.lacks() {
        let logged = source.feed(&desk.bytes(part.start, part.end - part.start).await?);
        first = first.or_else(|| logged.first().map(|logged| logged.at));
        for logged in logged {
            lanes.find(logged);
        }
        desk.rest(None).await;
    }
    let Some(first) = first.filter(|_| !lanes.all.is_empty()) else {
        let why = source.damage().unwrap_or_else(|| "The log tells nothing of a bus.".to_owned());
        return Err(unfit(Place::All, why));
    };
    lanes.number();
    // the times of an ASC file count from its date, the others from 1970
    let origin = if format.counts_from_date() { Nanos::new(0) } else { first };
    let start = if format.counts_from_date() {
        source.date().and_then(local)
    } else {
        utc(first)
    };
    let wanted = desk.choose(found(&request.file.name, start, &lanes)).await;
    match wanted.recordings.first() {
        Some(recording) => write(desk.open(recording).await?, Source::new(format, size), (lanes, origin)).await,
        None => Ok(RestOwned::default()),
    }
}

/// Writes what `source` tells on the tracks of `lanes`, whose clock has its 0 at `origin`.
async fn write(mut out: Recording<'_>, mut source: Source, (mut lanes, origin): (Lanes, Nanos<i64>)) -> ReadResult<RestOwned> {
    while let Some(part) = source.lacks() {
        for logged in source.feed(&out.bytes(part.start, part.end - part.start).await?) {
            lanes.put(logged, origin);
        }
        let is_last = source.lacks().is_none();
        for lane in lanes.all.values_mut() {
            if lane.piece.payload.len() >= PIECE || (is_last && !lane.piece.is_empty()) {
                out.item_columns(lane.number, core::mem::take(&mut lane.piece)).await?;
            }
        }
        out.rest(Some(share_read(source.read()))).await;
    }
    out.finish().await?;
    Ok(rest(source, &lanes))
}

/// What the items of a track are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Frames,
    Errors,
    States,
}

impl What {
    /// The label of the track of `bus`, as the streams of a device are called.
    fn label(self, bus: &str) -> String {
        match self {
            Self::Frames => FRAME_LABEL.to_owned(),
            Self::Errors => format!("{bus}.bus_errors"),
            Self::States => format!("{bus}.status"),
        }
    }

    /// The path of the item type in the crate of CAN buses.
    const fn path(self) -> &'static str {
        match self {
            Self::Frames => FRAME_PATH,
            Self::Errors => BUS_ERROR_PATH,
            Self::States => "Status",
        }
    }
}

/// A track while it is written.
#[derive(Debug)]
struct Lane {
    number: TrackNum,
    /// Where the last item stands, since the clock's 0.
    last: Nanos<i64>,
    /// The items that are not written yet.
    piece: EventItems,
}

/// The tracks of a log by their bus.
#[derive(Debug)]
struct Lanes {
    all: BTreeMap<(String, What), Lane>,
    /// Items that stand later than their time.
    late: Count<Item, u64>,
    /// Items of buses that have no track.
    homeless: Count<Item, u64>,
    /// How often a controller said that it lost frames.
    overruns: Count<Item, u64>,
}

impl Lanes {
    /// No track yet.
    const fn new() -> Self {
        let none = Count::new(0);
        Self { all: BTreeMap::new(), late: none, homeless: none, overruns: none }
    }

    /// Makes the tracks that `logged` needs, while there is room.
    fn find(&mut self, logged: Logged) {
        let bus = bus_name(&logged.bus);
        for (what, _) in items(logged.event) {
            let key = (bus.clone(), what);
            if self.all.len() < TRACKS_MAX && !self.all.contains_key(&key) {
                let lane = Lane {
                    // until all are found and numbered
                    number: TrackNum::MIN,
                    last: Nanos::new(0),
                    piece: EventItems::default(),
                };
                self.all.insert(key, lane);
            }
        }
    }

    /// Numbers the tracks from 1, in the order of their buses.
    fn number(&mut self) {
        for (number, lane) in (1..).zip(self.all.values_mut()) {
            lane.number = TrackNum::new(number);
        }
    }

    /// Adds the items of `logged` to their tracks, on a clock whose 0 is at `origin`.
    fn put(&mut self, logged: Logged, origin: Nanos<i64>) {
        if matches!(&logged.event, Event::Fault(fault) if fault.is_overrun) {
            count(&mut self.overruns);
        }
        let bus = bus_name(&logged.bus);
        let at = Nanos::new(logged.at.get().saturating_sub(origin.get()));
        for (what, item) in items(logged.event) {
            let Some(lane) = self.all.get_mut(&(bus.clone(), what)) else {
                count(&mut self.homeless);
                continue;
            };
            if at < lane.last {
                count(&mut self.late);
            }
            lane.last = lane.last.max(at);
            // a log says neither how long a frame took nor the bit rate
            lane.piece.starts.push(lane.last.get());
            lane.piece.ends.push(lane.last.get());
            lane.piece.flags.push(0);
            lane.piece.lengths.push(u32::try_from(item.len()).expect("a frame has at most 64 bytes"));
            lane.piece.payload.extend_from_slice(&item);
        }
    }
}

/// Counts one more.
fn count(items: &mut Count<Item, u64>) {
    *items = Count::new(items.get().saturating_add(1));
}

/// The bus of a log as a track may name it.
fn bus_name(said: &str) -> String {
    let mut bus = name(said);
    // the names in a capture may be longer than those of a text
    bus.truncate(bus.floor_char_boundary(BUS_NAME_MAX.get() as usize));
    if bus.trim().is_empty() { "?".to_owned() } else { bus }
}

/// `event` as the items of its tracks. An overrun is none: nobody knows how many frames it lost.
fn items(event: Event) -> Vec<(What, Vec<u8>)> {
    const ENCODES: &str = "the types of a bus encode into a growing buffer";
    match event {
        Event::Frame { frame, .. } => {
            let item = RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect(ENCODES);
            vec![(What::Frames, item)]
        }
        Event::Fault(fault) => {
            let error = fault.error.map(|error| (What::Errors, error.to_ww_bytes_owned().expect(ENCODES)));
            let state = fault.status.map(|status| (What::States, status.to_ww_bytes_owned().expect(ENCODES)));
            error.into_iter().chain(state).collect()
        }
    }
}

/// What only the writing of the whole log showed.
fn rest(source: Source, lanes: &Lanes) -> RestOwned {
    let late = (lanes.late.get() > 0).then(|| NoteOwned {
        level: NoteLevel::Doubtful,
        place: Place::All,
        text: format!(
            "Items that lie behind later ones of their bus, and stand later than they came: {}.",
            lanes.late.get()
        ),
    });
    let overruns = (lanes.overruns.get() > 0).then(|| {
        let times = lanes.overruns.get();
        format!("Times that the log says the controller lost frames, but not how many: {times}.")
    });
    let homeless = (lanes.homeless.get() > 0).then(|| {
        let items = lanes.homeless.get();
        format!("{items} items are left out: the log has more buses than the {TRACKS_MAX} tracks there may be.")
    });
    let left_out = source.lost().into_iter().chain(overruns).chain(homeless);
    RestOwned {
        notes: late.into_iter().collect(),
        left_out: left_out.map(|text| LeftOutOwned { text: sentence(&text), at: None }).collect(),
        ..RestOwned::default()
    }
}

/// The start of a log whose first item is `first` since 1970; none for a PC without a calendar.
fn utc(first: Nanos<i64>) -> Option<StartOwned> {
    is_date(&first).then(|| StartOwned::Utc { at: Tick(first.get()), known_to: KNOWN_TO })
}

/// The start of a log whose head says `date`, on a clock whose zone it does not name.
fn local(date: &str) -> Option<StartOwned> {
    let written = Written::read(date)?;
    let time = written.time?.since_midnight;
    Some(StartOwned::Local { date_time: DateTime { day: written.day, time }, zone: None })
}

/// What the log called `file_name` holds: the tracks of `lanes`.
fn found(file_name: &str, start: Option<StartOwned>, lanes: &Lanes) -> FoundOwned {
    let file_name = name(file_name);
    // the source a decoder names has the device's role, which is short
    let device = file_name.get(..file_name.floor_char_boundary(ROLE_MAX)).unwrap_or(&file_name);
    let tracks = lanes.all.iter().map(|((bus, what), lane)| FoundTrackOwned {
        def: track(lane.number, (bus.as_str(), *what), device),
        amount: None,
    });
    // it counts nanoseconds from the start of the log
    let clock = ClockDefOwned {
        key: ClockKey(1),
        origin: ClockOrigin::RunStart,
        rate: Rate::new(Magnitude::new(PER_SECOND, 1, 0, 0, 0)),
        resolution: MagnitudeOf::new(Magnitude::new(1, PER_SECOND, 0, 0, 0)),
        label: "nanoseconds".to_owned(),
    };
    let recording = RecordingOwned {
        name: file_name.clone(),
        conditions: vec![],
        start,
        about: None,
        clocks: vec![FoundClockOwned { number: CLOCK, clock }],
        bundles: vec![BundleOwned { hash: api_hash(BUNDLE).to_vec(), bytes: BUNDLE.to_vec() }],
        tracks: tracks.collect(),
    };
    FoundOwned { recordings: vec![recording], ..FoundOwned::default() }
}

/// The track `number` with `what` a log tells of `bus`, the log being the `device`, as a session has it.
fn track(number: TrackNum, (bus, what): (&str, What), device: &str) -> TrackDefOwned {
    let label = what.label(bus);
    let mut dimensions = vec![(DEVICE_DIMENSION, device)];
    if what == What::Frames {
        // the label of the others names the bus
        dimensions.insert(0, (BUS_DIMENSION, bus));
    }
    let spans = what == What::Frames && frame_track(&dimensions).spans;
    let mut segments = vec![Segment::Name(&label)];
    segments.extend(dimensions.iter().map(|(_, value)| Segment::Name(value)));
    TrackDefOwned {
        number,
        key: track_key(TRACK_KEY_ROOT, &segments),
        clock: CLOCK,
        dimensions: dimensions
            .iter()
            .map(|(name, value)| DimensionOwned { name: (*name).to_owned(), value: (*value).to_owned() })
            .collect(),
        items: ItemsOwned::ShrinkWrap(TypeRefOwned {
            bundle: api_hash(BUNDLE).to_vec(),
            krate: FULL_VERSION.make_owned(),
            path: what.path().to_owned(),
            wire: Some(WIRE),
        }),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef {
            ends: if spans { Ends::Spans } else { Ends::Instants },
            flags: false,
        }),
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
        label,
    }
}
