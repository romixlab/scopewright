//! Where the changes of the signals go: a track of items for each signal.
//!
//! [Keep] is all that the reading of a file knows of it. [Tracks] writes items, as the store has no track of level changes
//! with nine levels. Once it has one, this is the only file to change.

use crate::Levels;
use crate::vcd::{Kind, Moment, Signal, Signals, Step};
use eventfull_reader_module::api::FoundTrackOwned;
use eventfull_reader_module::{BundleOwned, EventItems, Recording, Result as ReadResult};
use sw_can_items::SIGNAL_NUMBER_PATH;
use sw_can_items::SignalNumber;
use sw_items::ItemCrate;
use sw_items::tape::FILE_DIMENSION;
use sw_items::wave::{
    WAVE_FINE_NUMBER_PATH, WAVE_LEVELS_PATH, WAVE_PLANE_MAX, WAVE_TEXT_MAX, WAVE_TEXT_PATH, WaveFineNumber, WaveLevelsOwned, WaveTextOwned,
    WaveTime,
};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Bytes;
use ww_tape::{
    ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, Segment, TrackDefOwned, TrackKindOwned, TrackNum, TrackRepeat, TypeRefOwned,
    track_key,
};

/// Bytes of items after which they are to be written: a change of a few bytes may set thousands of bits.
pub const WAITING_MAX: Bytes<u64> = Bytes::new(4 << 20);
/// Bytes of items of a track that are worth a write.
const PIECE: Bytes<u64> = Bytes::new(64 << 10);
/// The bytes of an item beside its value: two times, the flags and the length.
const ITEM_SIDE: Bytes<u64> = Bytes::new(24);
/// The root of the keys of a session's tracks, as `sw_capture` has it: a track gets the key it has in a session.
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;

/// What a signal has from a moment on.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// The levels of its bits.
    Levels(Levels),
    /// A real number, which is finite.
    Number(f64),
    /// A text of at most [WAVE_TEXT_MAX] bytes.
    Text(String),
    /// Nothing: it happened.
    Event,
}

/// Takes the changes of signals. A signal is named by its place among [Signals::taken].
pub trait Keep {
    /// The signal at the place `signal` has the `value` from `at` on. No moment is before the last one.
    fn change(&mut self, signal: usize, at: Moment, value: &Value);

    /// The file ends at `at`.
    fn end(&mut self, at: Moment);

    /// Whether what it holds is to be taken before the next change.
    fn is_full(&self) -> bool;
}

/// Which items a track has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Items {
    Levels,
    Text,
    Event,
    /// Numbers at whole nanoseconds, which is what a timeline draws best.
    Number,
    /// Numbers that may stand between two nanoseconds.
    FineNumber,
}

impl Items {
    fn of(kind: Kind, step: Step) -> Self {
        match kind {
            Kind::Levels(_) => Self::Levels,
            Kind::Text => Self::Text,
            Kind::Event => Self::Event,
            Kind::Number if step.is_fine() => Self::FineNumber,
            Kind::Number => Self::Number,
        }
    }

    /// Where its item type is defined.
    fn defined(self) -> (&'static ItemCrate, &'static str) {
        match self {
            Self::Levels => (&sw_items::ITEMS, WAVE_LEVELS_PATH),
            Self::Text | Self::Event => (&sw_items::ITEMS, WAVE_TEXT_PATH),
            Self::Number => (&sw_can_items::ITEMS, SIGNAL_NUMBER_PATH),
            Self::FineNumber => (&sw_items::ITEMS, WAVE_FINE_NUMBER_PATH),
        }
    }

    /// Whether an item lasts until the next one.
    fn lasts(self) -> bool {
        matches!(self, Self::Levels | Self::Text)
    }
}

/// The track of a signal.
#[derive(Debug)]
struct Lane {
    number: TrackNum,
    items: Items,
    /// The value that lasts still, and since when.
    open: Option<(Moment, Value)>,
    waiting: EventItems,
}

impl Lane {
    /// The bytes of its items that are not written yet.
    fn held(&self) -> Bytes<u64> {
        Bytes::new(self.waiting.payload.len() as u64 + self.waiting.starts.len() as u64 * ITEM_SIDE.get())
    }

    /// Adds the item of `value` from `start` to `end`.
    fn push(&mut self, (start, end): (Moment, Moment), value: &Value) {
        let item = self.item(value, start.beyond);
        self.waiting.starts.push(start.at.get());
        self.waiting.ends.push(end.at.get());
        self.waiting.flags.push(0);
        let length = u32::try_from(item.len()).expect("an item holds planes or a text, which have a limit");
        self.waiting.lengths.push(length);
        self.waiting.payload.extend_from_slice(&item);
    }

    /// The bytes of the item that holds `value`, which stands `time` behind its nanosecond.
    fn item(&self, value: &Value, time: WaveTime) -> Vec<u8> {
        let item = match value {
            Value::Levels(levels) => levels_item(levels, time).to_ww_bytes_owned(),
            Value::Number(value) if self.items == Items::Number => SignalNumber { value: *value }.to_ww_bytes_owned(),
            Value::Number(value) => WaveFineNumber { value: *value, time }.to_ww_bytes_owned(),
            Value::Text(text) => {
                let text = MaxLen::<_, WAVE_TEXT_MAX>::new(text.clone()).expect("the reader cuts a text to the most");
                WaveTextOwned { text: Some(text), time }.to_ww_bytes_owned()
            }
            Value::Event => WaveTextOwned { text: None, time }.to_ww_bytes_owned(),
        };
        item.expect("a value within its limits has bytes")
    }
}

/// `levels` as an item that stands `time` behind its nanosecond.
fn levels_item(levels: &Levels, time: WaveTime) -> WaveLevelsOwned {
    let plane = |bytes| MaxLen::<Vec<u8>, WAVE_PLANE_MAX>::new(bytes).expect("a signal has at most as many bits as a plane");
    let [value, other, weak, special] = levels.clone().into_planes().map(plane);
    WaveLevelsOwned { width: levels.width(), value, other, weak, special, time }
}

/// Writes a track for each signal.
#[derive(Debug)]
pub struct Tracks {
    lanes: Vec<Lane>,
    /// The bytes of all items that are not written yet.
    held: Bytes<u64>,
}

impl Keep for Tracks {
    fn change(&mut self, signal: usize, at: Moment, value: &Value) {
        let Some(lane) = self.lanes.get_mut(signal) else { return };
        let before = lane.held();
        if !lane.items.lasts() {
            lane.push((at, at), value);
        } else if lane.open.as_ref().is_none_or(|(_, open)| open != value)
            && let Some((since, last)) = lane.open.replace((at, value.clone()))
        {
            lane.push((since, at), &last);
        }
        self.held = Bytes::new(self.held.get() + lane.held().get() - before.get());
    }

    fn end(&mut self, at: Moment) {
        for lane in &mut self.lanes {
            let before = lane.held();
            if let Some((since, last)) = lane.open.take() {
                lane.push((since, at), &last);
            }
            self.held = Bytes::new(self.held.get() + lane.held().get() - before.get());
        }
    }

    fn is_full(&self) -> bool {
        self.held >= WAITING_MAX
    }
}

impl Tracks {
    /// Tracks without items for `signals`, whose times count in `step`.
    pub fn new(signals: &Signals, step: Step) -> Self {
        let lanes = signals.taken().iter().zip(1..).map(|(signal, number)| Lane {
            number: TrackNum::new(number),
            items: Items::of(signal.kind, step),
            open: None,
            waiting: EventItems::default(),
        });
        Self { lanes: lanes.collect(), held: Bytes::new(0) }
    }

    /// The tracks of `signals` in the file called `file_name`, on `clock`, with the definitions of their items.
    pub fn defined(&self, signals: &Signals, (file_name, clock): (&str, ClockNum)) -> (Vec<FoundTrackOwned>, Vec<BundleOwned>) {
        let mut bundles: Vec<BundleOwned> = Vec::new();
        let mut tracks = Vec::new();
        for (lane, signal) in self.lanes.iter().zip(signals.taken()) {
            let (items, _) = lane.items.defined();
            if !bundles.iter().any(|known| known.hash == items.hash) {
                bundles.push(BundleOwned { hash: items.hash.to_vec(), bytes: items.bundle.to_vec() });
            }
            let def = track(lane, signal, (file_name, clock));
            tracks.push(FoundTrackOwned { def, amount: None });
        }
        (tracks, bundles)
    }

    /// Takes the items of each track that has at least `bytes_min` of them.
    pub fn take(&mut self, bytes_min: Bytes<u64>) -> Vec<(TrackNum, EventItems)> {
        let mut taken = Vec::new();
        for lane in &mut self.lanes {
            let held = lane.held();
            if held.get() > 0 && held >= bytes_min {
                taken.push((lane.number, core::mem::take(&mut lane.waiting)));
                self.held = Bytes::new(self.held.get() - held.get());
            }
        }
        taken
    }

    /// Writes what is worth a write to `out`, all of it where there is much.
    pub(crate) async fn write(&mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        let bytes_min = if self.is_full() { Bytes::new(1) } else { PIECE };
        self.write_from(out, bytes_min).await
    }

    /// Writes everything that is left to `out`.
    pub(crate) async fn write_all(&mut self, out: &mut Recording<'_>) -> ReadResult<()> {
        self.write_from(out, Bytes::new(1)).await
    }

    async fn write_from(&mut self, out: &mut Recording<'_>, bytes_min: Bytes<u64>) -> ReadResult<()> {
        for (number, items) in self.take(bytes_min) {
            out.item_columns(number, items).await?;
        }
        Ok(())
    }
}

/// The track of `signal` in the file called `file_name`, as a session has it.
fn track(lane: &Lane, signal: &Signal, (file_name, clock): (&str, ClockNum)) -> TrackDefOwned {
    let (items, path) = lane.items.defined();
    let segments = [Segment::Name(&signal.label), Segment::Name(file_name)];
    TrackDefOwned {
        number: lane.number,
        key: track_key(TRACK_KEY_ROOT, &segments),
        clock,
        items: ItemsOwned::ShrinkWrap(TypeRefOwned {
            bundle: items.hash.to_vec(),
            krate: items.version.make_owned(),
            path: path.to_owned(),
            wire: Some(items.wire),
        }),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef {
            ends: if lane.items.lasts() { Ends::Spans } else { Ends::Instants },
            flags: false,
        }),
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
        label: signal.label.clone(),
        dimensions: vec![DimensionOwned { name: FILE_DIMENSION.to_owned(), value: file_name.to_owned() }],
    }
}
