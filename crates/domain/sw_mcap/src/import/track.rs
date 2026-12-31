//! What a file holds, as the app is told: a recording with its clock, its tracks and the definitions of their items.

use super::board::Board;
use super::items::Lane;
use eventfull_reader_module::BundleOwned;
use eventfull_reader_module::api::{FoundClockOwned, FoundOwned, FoundTrackOwned, RecordingOwned, StartOwned};
use eventfull_reader_module::tables::name;
use eventfull_time::{ClockDefOwned, ClockKey, ClockOrigin, Rate, Tick};
use shrink_wrap::prelude::*;
use std::collections::BTreeSet;
use sw_api_types::ROLE_MAX;
use sw_can::log::BUS_NAME_MAX;
use sw_can::{BUS_DIMENSION, FRAME_LABEL, FRAME_PATH, frame_track};
use sw_can_items::{SIGNAL_NUMBER_PATH, SIGNAL_QUANTITY_PATH, SIGNAL_STATE_PATH};
use sw_items::ItemCrate;
use sw_items::i2c::DEVICE_DIMENSION;
use sw_items::script::SCRIPT_ITEM_PATH;
use sw_items::tape::{FILE_DIMENSION, is_date};
use ww_api::ww_version::{FullVersion, WireVersion};
use ww_can_bus::{RxFrame, RxFrameOwned};
use ww_self::hash::api_hash;
use ww_si::Nanos;
use ww_tape::{
    ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, Magnitude, MagnitudeOf, Segment, TrackDefOwned, TrackKindOwned, TrackRepeat,
    TypeRefOwned, track_key,
};

/// Most tracks of a file. The fields past them are told as left out.
pub(super) const TRACKS_MAX: usize = 1_000;
/// Most bytes of a label before the number that tells it from an equal one.
const LABEL_BYTES_MAX: usize = 240;
/// The clock of the file.
const CLOCK: ClockNum = ClockNum::new(1);
/// Its ticks in a second.
const PER_SECOND: u64 = 1_000_000_000;
/// The root of the keys of a session's tracks, as `sw_capture` has it: a track gets the key it has in a session.
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;

/// The bundle of [FrameItems], with every type it reaches defined in it. That of `ww_can_bus` alone names types of other
/// crates, which whoever reads the items would need too.
const FRAMES: &[u8] = ww_api::type_bundle!(crate::FrameItems);

/// The item of a track of CAN frames. It is what the bundle is made from, and no value of it is written.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct FrameItems<'i> {
    pub frame: RxFrame<'i>,
}

/// Where the item type of a track is defined.
struct Defined {
    hash: Vec<u8>,
    bundle: &'static [u8],
    version: FullVersion<'static>,
    wire: WireVersion,
    path: &'static str,
}

impl Defined {
    /// The type at `path` of `items`, whose bundle is whole.
    fn of(items: &'static ItemCrate, path: &'static str) -> Self {
        Self {
            hash: items.hash.to_vec(),
            bundle: items.bundle,
            version: items.version,
            wire: items.wire,
            path,
        }
    }
}

/// What the items of a track are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Quantity,
    Number,
    State,
    Line,
    Frame,
}

impl What {
    /// Where its item type is defined.
    fn item(self) -> Defined {
        match self {
            Self::Quantity => Defined::of(&sw_can_items::ITEMS, SIGNAL_QUANTITY_PATH),
            Self::Number => Defined::of(&sw_can_items::ITEMS, SIGNAL_NUMBER_PATH),
            Self::State => Defined::of(&sw_can_items::ITEMS, SIGNAL_STATE_PATH),
            Self::Line => Defined::of(&sw_items::ITEMS, SCRIPT_ITEM_PATH),
            Self::Frame => Defined {
                hash: api_hash(FRAMES).to_vec(),
                bundle: FRAMES,
                version: ww_can_bus::FULL_VERSION,
                wire: ww_can_bus::WIRE,
                path: FRAME_PATH,
            },
        }
    }
}

/// `said`, with a number behind it where one of `taken` is the same.
pub(super) fn unique(said: &str, taken: &mut BTreeSet<String>) -> String {
    let short = said.get(..said.floor_char_boundary(LABEL_BYTES_MAX)).unwrap_or(said);
    let mut made = short.to_owned();
    let mut number = 2_u32;
    while !taken.insert(made.clone()) {
        made = format!("{short}~{number}");
        number += 1;
    }
    made
}

/// The topic `said` as the name of a bus, with room for a number behind it.
pub(super) fn bus_name(said: &str) -> String {
    const NUMBER_BYTES: usize = 6;
    let most = BUS_NAME_MAX.get() as usize - NUMBER_BYTES;
    said.get(..said.floor_char_boundary(most)).unwrap_or(said).to_owned()
}

/// What the file called `file_name` holds: the tracks of `board`.
pub(super) fn found(file_name: &str, board: &Board) -> FoundOwned {
    let file_name = name(file_name);
    let mut tracks = Vec::new();
    let mut bundles: Vec<BundleOwned> = Vec::new();
    for (lane, what) in board.topics.iter().flat_map(|topic| topic.lanes()) {
        let Defined { hash, bundle, .. } = what.item();
        if !bundles.iter().any(|known| known.hash == hash) {
            bundles.push(BundleOwned { hash, bytes: bundle.to_vec() });
        }
        tracks.push(FoundTrackOwned { def: track(lane, what, &file_name), amount: None });
    }
    let recording = RecordingOwned {
        name: file_name,
        conditions: vec![],
        start: board.span.and_then(|(first, _)| start(first)),
        about: None,
        clocks: vec![FoundClockOwned { number: CLOCK, clock: clock() }],
        bundles,
        tracks,
    };
    FoundOwned { recordings: vec![recording], ..FoundOwned::default() }
}

/// The start of a file whose first message was logged at `first`; none where that counts from no date.
fn start(first: Nanos<u64>) -> Option<StartOwned> {
    let first = Nanos::new(i64::try_from(first.get()).ok()?);
    is_date(&first).then(|| StartOwned::Utc { at: Tick(first.get()), known_to: Nanos::new(1) })
}

/// A clock that counts nanoseconds from the first message.
fn clock() -> ClockDefOwned {
    ClockDefOwned {
        key: ClockKey(1),
        origin: ClockOrigin::RunStart,
        rate: Rate::new(Magnitude::new(PER_SECOND, 1, 0, 0, 0)),
        resolution: MagnitudeOf::new(Magnitude::new(1, PER_SECOND, 0, 0, 0)),
        label: "nanoseconds".to_owned(),
    }
}

/// The track of `lane` with `what` the file called `file_name` tells, as a session has it.
fn track(lane: &Lane, what: What, file_name: &str) -> TrackDefOwned {
    // the source a decoder names has the device's role, which is short
    let device = file_name.get(..file_name.floor_char_boundary(ROLE_MAX)).unwrap_or(file_name);
    let (label, dimensions) = match what {
        What::Frame => (FRAME_LABEL, vec![(BUS_DIMENSION, lane.label.as_str()), (DEVICE_DIMENSION, device)]),
        _ => (lane.label.as_str(), vec![(FILE_DIMENSION, file_name)]),
    };
    let is_span = match what {
        What::Frame => frame_track(&dimensions).spans,
        What::State => true,
        What::Quantity | What::Number | What::Line => false,
    };
    let mut segments = vec![Segment::Name(label)];
    segments.extend(dimensions.iter().map(|(_, value)| Segment::Name(value)));
    let item = what.item();
    TrackDefOwned {
        number: lane.number,
        key: track_key(TRACK_KEY_ROOT, &segments),
        clock: CLOCK,
        items: ItemsOwned::ShrinkWrap(TypeRefOwned {
            bundle: item.hash,
            krate: item.version.make_owned(),
            path: item.path.to_owned(),
            wire: Some(item.wire),
        }),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef {
            ends: if is_span { Ends::Spans } else { Ends::Instants },
            flags: false,
        }),
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
        label: label.to_owned(),
        dimensions: dimensions
            .iter()
            .map(|(name, value)| DimensionOwned { name: (*name).to_owned(), value: (*value).to_owned() })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::unique;
    use std::collections::BTreeSet;

    #[test]
    fn equal_labels_get_numbers() {
        let mut taken = BTreeSet::new();
        let labels = ["imu", "imu", "imu~2"].map(|label| unique(label, &mut taken));
        assert_eq!(labels, ["imu", "imu~2", "imu~2~2"]);
    }
}
