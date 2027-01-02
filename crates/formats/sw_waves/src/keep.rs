//! Where the changes of the signals go: banks for those with levels, a track of items for each other one.
//!
//! [Keep] is all that the reading of a file knows of it. A bank keeps its times in nanoseconds. So where the times of a file
//! may lie between two, each signal with levels is a track of items too, and what a time has beyond its nanosecond stands in
//! the item.

mod bank;

use crate::Levels;
use crate::signals::{Kind, Signals};
use crate::time::{Moment, Step};
use bank::Bank;
pub use bank::LevelChanges;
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
/// The last segment of a bank's key, as `sw_capture` has it.
const BANK_SEGMENT: &str = "bank";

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

    /// Its item type as a track names it.
    fn reference(self) -> ItemsOwned {
        let (items, path) = self.defined();
        ItemsOwned::ShrinkWrap(TypeRefOwned {
            bundle: items.hash.to_vec(),
            krate: items.version.make_owned(),
            path: path.to_owned(),
            wire: Some(items.wire),
        })
    }

    /// How its items lie in time.
    fn kind(self) -> TrackKindOwned {
        TrackKindOwned::Events(EventsDef {
            ends: if self.lasts() { Ends::Spans } else { Ends::Instants },
            flags: false,
        })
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

/// Where the changes of a signal go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// The signal of this number in the bank at this place.
    Bank(usize, u32),
    /// The track at this place among those of items.
    Lane(usize),
}

impl Place {
    /// The number in the bank at the place `bank`; `None` for one that is not in it.
    fn in_bank(self, bank: usize) -> Option<u32> {
        match self {
            Self::Bank(place, number) if place == bank => Some(number),
            Self::Bank(..) | Self::Lane(_) => None,
        }
    }
}

/// Tells whether a change lies between two nanoseconds, and keeps nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Finest {
    is_fine: bool,
}

impl Finest {
    /// Whether one did so far.
    pub const fn is_fine(self) -> bool {
        self.is_fine
    }
}

impl Keep for Finest {
    fn change(&mut self, _signal: usize, at: Moment, _value: &Value) {
        self.is_fine |= at.beyond != WaveTime::Whole;
    }

    fn end(&mut self, at: Moment) {
        self.is_fine |= at.beyond != WaveTime::Whole;
    }

    /// The first one tells it, so no more is read.
    fn is_full(&self) -> bool {
        self.is_fine
    }
}

/// Writes the banks and the tracks of the other signals.
#[derive(Debug)]
pub struct Tracks {
    /// The signals with levels, in one bank up to its limits and then in the next; none where the file has no such signals, or
    /// where they are tracks of items. Their tracks are the first ones.
    banks: Vec<Bank>,
    lanes: Vec<Lane>,
    /// Where each signal goes, by its place among those taken in.
    places: Vec<Place>,
    /// The bytes of all items that are not written yet.
    held: Bytes<u64>,
}

impl Keep for Tracks {
    fn change(&mut self, signal: usize, at: Moment, value: &Value) {
        let lane = match self.places.get(signal) {
            Some(Place::Lane(lane)) => self.lanes.get_mut(*lane),
            Some(Place::Bank(bank, number)) => {
                if let (Some(bank), Value::Levels(levels)) = (self.banks.get_mut(*bank), value) {
                    let added = bank.change(*number, at.at, levels);
                    self.held = Bytes::new(self.held.get() + added.get());
                }
                return;
            }
            None => None,
        };
        let Some(lane) = lane else { return };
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
        for bank in &mut self.banks {
            bank.end(at.at);
        }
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
    /// Tracks without changes for `signals`, whose times count in `step`.
    pub fn new(signals: &Signals, step: Step) -> Self {
        let in_bank = |kind| matches!(kind, Kind::Levels(_)) && !step.is_fine();
        let last = signals.taken().iter().filter(|signal| in_bank(signal.kind)).map(|signal| signal.bank).max();
        let mut sizes = vec![0_u32; last.map_or(0, |last| last + 1)];
        let banks: Vec<Bank> = (1..).map(|number| Bank::new(TrackNum::new(number))).take(sizes.len()).collect();
        let (mut lanes, mut places) = (Vec::new(), Vec::with_capacity(signals.taken().len()));
        for signal in signals.taken() {
            let size = sizes.get_mut(signal.bank).filter(|_| in_bank(signal.kind));
            if let Some(size) = size {
                places.push(Place::Bank(signal.bank, *size));
                *size += 1;
            } else {
                places.push(Place::Lane(lanes.len()));
                let number = u32::try_from(banks.len() + lanes.len() + 1).expect("the tracks have a limit");
                lanes.push(Lane {
                    number: TrackNum::new(number),
                    items: Items::of(signal.kind, step),
                    open: None,
                    waiting: EventItems::default(),
                });
            }
        }
        Self { banks, lanes, places, held: Bytes::new(0) }
    }

    /// The tracks of `signals` in the file called `file_name`, on `clock`, with the definitions of their items.
    pub fn defined(&self, signals: &Signals, (file_name, clock): (&str, ClockNum)) -> (Vec<FoundTrackOwned>, Vec<BundleOwned>) {
        let mut bundles: Vec<BundleOwned> = Vec::new();
        let mut defs = Vec::new();
        for (bank, place) in self.banks.iter().zip(0_usize..) {
            let numbers: Vec<Option<u32>> = self.places.iter().map(|signal| signal.in_bank(place)).collect();
            let kind = TrackKindOwned::Levels(bank::shape(signals, &numbers));
            // a bank goes by the name of the file, and its signals by their scopes below it
            let label = bank_label(file_name, place);
            let named = Named { label: &label, file_name, is_bank: true };
            defs.push(track((bank.number, clock), &named, ItemsOwned::RawBytes, kind));
        }
        for (place, signal) in self.places.iter().zip(signals.taken()) {
            let Place::Lane(lane) = place else { continue };
            let Some(lane) = self.lanes.get(*lane) else { continue };
            let (items, _) = lane.items.defined();
            if !bundles.iter().any(|known| known.hash == items.hash) {
                bundles.push(BundleOwned { hash: items.hash.to_vec(), bytes: items.bundle.to_vec() });
            }
            let named = Named { label: &signal.label, file_name, is_bank: false };
            defs.push(track((lane.number, clock), &named, lane.items.reference(), lane.items.kind()));
        }
        (defs.into_iter().map(|def| FoundTrackOwned { def, amount: None }).collect(), bundles)
    }

    /// Takes the changes of each bank.
    pub fn take_levels(&mut self) -> Vec<(TrackNum, LevelChanges)> {
        let taken: Vec<_> = self.banks.iter_mut().map(|bank| (bank.number, bank.take())).collect();
        let held: u64 = taken.iter().map(|(_, changes)| changes.held().get()).sum();
        self.held = Bytes::new(self.held.get() - held);
        taken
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
        for (number, changes) in self.take_levels() {
            for (signal, at, levels) in changes.iter() {
                out.change(number, signal, at, levels).await?;
            }
        }
        for bank in &self.banks {
            // the file goes on from here, so nothing changes before it any more
            if let Some(now) = bank.now() {
                out.advance(bank.number, now).await?;
            }
        }
        Ok(())
    }
}

/// How a track is named.
#[derive(Debug, Clone, Copy)]
struct Named<'n> {
    label: &'n str,
    file_name: &'n str,
    is_bank: bool,
}

/// The name of the bank at `place` of the file called `file_name`: `adder.vcd`, then `adder.vcd (2)`.
fn bank_label(file_name: &str, place: usize) -> String {
    match place {
        0 => file_name.to_owned(),
        _ => format!("{file_name} ({})", place + 1),
    }
}

/// A track of the file with `items`, as a session has it.
fn track((number, clock): (TrackNum, ClockNum), named: &Named<'_>, items: ItemsOwned, kind: TrackKindOwned) -> TrackDefOwned {
    let mut segments = vec![Segment::Name(named.label), Segment::Name(named.file_name)];
    if named.is_bank {
        segments.push(Segment::Name(BANK_SEGMENT));
    }
    TrackDefOwned {
        number,
        key: track_key(TRACK_KEY_ROOT, &segments),
        clock,
        items,
        repeat: TrackRepeat::Stream,
        kind,
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
        label: named.label.to_owned(),
        dimensions: vec![DimensionOwned {
            name: FILE_DIMENSION.to_owned(),
            value: named.file_name.to_owned(),
        }],
    }
}
