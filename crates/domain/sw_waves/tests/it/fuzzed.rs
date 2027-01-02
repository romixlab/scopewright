//! Any bytes as a file with waveforms, for the fuzz target of each format, the replay of its corpus and the other tests.

use core::pin::pin;
use core::task::{Context, Poll, Waker};
use std::collections::BTreeSet;
use sw_waves::keep::{Finest, Keep, LevelChanges, Tracks, Value, WAITING_MAX};
use sw_waves::vcd::{BANKS_MAX, Counts, Kind, Moment, Pause, SIGNALS_MAX, Signals, Step};
use sw_waves::{FST, GHW, VCD, fst, ghw, vcd};
use ww_si::Bytes;
use ww_tape::bank::BANK_SIGNALS_MAX;

/// More than the items that are made at once: two for every signal, its last change and its end with the file.
const CHANGE_MAX: Bytes<u64> = Bytes::new((SIGNALS_MAX as u64 * 8) << 10);

/// Writes the items as the app does, and checks what comes against what a reader of a file promises.
struct Checked {
    kinds: Vec<Kind>,
    tracks: Tracks,
    last: Moment,
    changes: u64,
}

impl Checked {
    /// For a file with `signals`, whose times count in `step`.
    fn new(signals: &Signals, step: Step) -> Self {
        let most = if step.is_fine() {
            SIGNALS_MAX
        } else {
            BANKS_MAX * BANK_SIGNALS_MAX
        };
        assert!(signals.taken().len() <= most, "{} signals", signals.taken().len());
        Self {
            kinds: signals.taken().iter().map(|signal| signal.kind).collect(),
            tracks: Tracks::new(signals, step),
            last: Moment::ZERO,
            changes: 0,
        }
    }
}

impl Keep for Checked {
    fn change(&mut self, signal: usize, at: Moment, value: &Value) {
        let kind = self.kinds.get(signal).expect("a signal that is taken in");
        let fits = match (kind, value) {
            (Kind::Levels(width), Value::Levels(levels)) => levels.width() == *width,
            (Kind::Number, Value::Number(number)) => number.is_finite(),
            (Kind::Text, Value::Text(_)) | (Kind::Event, Value::Event) => true,
            _ => false,
        };
        assert!(fits, "{value:?} for {kind:?}");
        assert!(at.at >= self.last.at, "{at:?} behind {:?}", self.last);
        self.last = at;
        self.changes += 1;
        self.tracks.change(signal, at, value);
    }

    fn end(&mut self, at: Moment) {
        assert!(at.at >= self.last.at, "it ends at {at:?}, before {:?}", self.last);
        self.tracks.end(at);
    }

    fn is_full(&self) -> bool {
        self.tracks.is_full()
    }
}

/// The changes of a file of either format that is read from its start to its end.
enum Changes {
    Vcd(vcd::Changes),
    Ghw(ghw::Changes),
}

impl Changes {
    fn read(&mut self, keep: &mut Checked) -> Pause {
        match self {
            Self::Vcd(changes) => changes.read(keep),
            Self::Ghw(changes) => changes.read(keep),
        }
    }

    fn feed(&mut self, piece: Vec<u8>, is_last: bool) {
        match self {
            Self::Vcd(changes) => changes.feed(piece, is_last),
            Self::Ghw(changes) => changes.feed(piece, is_last),
        }
    }

    fn counts(&self) -> Counts {
        match self {
            Self::Vcd(changes) => changes.counts().clone(),
            Self::Ghw(changes) => changes.counts().clone(),
        }
    }
}

/// Reads `file` by the reader with the id `format` in pieces of `size` bytes and says how many changes it has and what was
/// wrong with them.
///
/// # Errors
///
/// Its definitions do not read: the sentence that says why.
///
/// # Panics
///
/// When the reader stands still, holds more than it may or breaks the order of the items: what the fuzzer looks for.
pub fn read(format: &str, file: &[u8], size: usize) -> Result<(u64, Counts), String> {
    match format {
        VCD => {
            let mut head = vcd::Head::new(BTreeSet::new());
            definitions(file, size, |piece, is_last| head.feed(piece, is_last).map_err(|error| error.to_string()))?;
            let (step, at) = (head.step().unwrap_or_default(), head.at());
            let keep = Checked::new(head.signals(), step);
            let changes = vcd::Changes::new(head.into_signals(), step, at);
            Ok(values((file, size, at), Changes::Vcd(changes), keep))
        }
        GHW => {
            let mut head = ghw::Head::new(BTreeSet::new());
            definitions(file, size, |piece, is_last| head.feed(piece, is_last).map_err(|error| error.to_string()))?;
            let mut finest = Finest::default();
            reads((file, size, head.at()), &mut ghw::Changes::new(head.clone()), &mut finest);
            head.settle(finest.is_fine());
            let (step, at) = (head.grain(), head.at());
            let keep = Checked::new(head.signals(), step);
            Ok(values((file, size, at), Changes::Ghw(ghw::Changes::new(head)), keep))
        }
        FST => blocks(file),
        _ => panic!("no reader {format}"),
    }
}

/// Hands the pieces of `file` to `feed` until that has the definitions.
fn definitions(file: &[u8], size: usize, mut feed: impl FnMut(Vec<u8>, bool) -> Result<bool, String>) -> Result<(), String> {
    let mut left = file;
    loop {
        let (piece, rest) = left.split_at(size.min(left.len()));
        left = rest;
        if feed(piece.to_vec(), rest.is_empty())? {
            return Ok(());
        }
    }
}

/// Goes through the `changes` of `file` from the byte `at` on, up to the first between two nanoseconds.
fn reads((file, size, at): (&[u8], usize, Bytes<u64>), changes: &mut ghw::Changes, finest: &mut Finest) {
    let at = usize::try_from(at.get()).expect("a place in the file");
    let mut left = file.get(at..).expect("the definitions end in the file");
    while changes.read(finest) == Pause::Piece {
        let (piece, rest) = left.split_at(size.min(left.len()));
        left = rest;
        changes.feed(piece.to_vec(), rest.is_empty());
    }
}

/// Reads the changes behind the byte `at` of `file`.
fn values((file, size, at): (&[u8], usize, Bytes<u64>), mut changes: Changes, mut keep: Checked) -> (u64, Counts) {
    let at = usize::try_from(at.get()).expect("a place in the file");
    let mut left = file.get(at..).expect("the definitions end in the file");
    loop {
        match changes.read(&mut keep) {
            Pause::End => break,
            Pause::Piece => {
                let (piece, rest) = left.split_at(size.min(left.len()));
                left = rest;
                changes.feed(piece.to_vec(), rest.is_empty());
            }
            Pause::Full => {}
        }
        take(&mut keep.tracks);
    }
    take(&mut keep.tracks);
    (keep.changes, changes.counts())
}

/// A file in memory.
struct InMemory<'f>(&'f [u8]);

impl fst::File for InMemory<'_> {
    type Error = String;

    async fn bytes(&mut self, at: Bytes<u64>, length: Bytes<u64>) -> Result<Vec<u8>, String> {
        let end = at.get().checked_add(length.get()).expect("the reader compares the lengths");
        let range = usize::try_from(at.get()).expect("it fits")..usize::try_from(end).expect("it fits");
        Ok(self.0.get(range).expect("the reader asks for bytes within the file").to_vec())
    }
}

/// What `work` comes to, which never waits: the bytes it asks for are in memory.
fn done<T>(work: impl Future<Output = T>) -> T {
    match pin!(work).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(done) => done,
        Poll::Pending => panic!("it waits for bytes that are there"),
    }
}

/// Reads an FST `file`, which is asked for by place and not in pieces.
fn blocks(file: &[u8]) -> Result<(u64, Counts), String> {
    let sentence = |failure: fst::Failure<String>| match failure {
        fst::Failure::File(why) => why,
        fst::Failure::Format(error) => error.to_string(),
    };
    let mut memory = InMemory(file);
    let size = Bytes::new(file.len() as u64);
    let head = done(fst::open(&mut memory, size, BTreeSet::new())).map_err(sentence)?;
    let mut keep = Checked::new(head.signals(), head.step());
    let mut changes = fst::Changes::new(head);
    loop {
        match changes.read(&mut keep) {
            Pause::End => break,
            Pause::Piece => done(changes.load(&mut memory)).map_err(sentence)?,
            Pause::Full => {}
        }
        take(&mut keep.tracks);
    }
    take(&mut keep.tracks);
    Ok((keep.changes, changes.counts().clone()))
}

/// Checks the changes of a bank and says how many bytes their planes have.
fn levels(changes: &LevelChanges) -> u64 {
    assert!(changes.iter().is_sorted_by_key(|(_, at, _)| at), "the changes are in order");
    let words = changes.iter().map(|(_, _, levels)| {
        let strength = levels.strength.map_or(0, |strength| strength.weak.len() + strength.special.len());
        levels.value.len() + levels.other.map_or(0, <[u64]>::len) + strength
    });
    words.sum::<usize>() as u64 * 8
}

/// Takes all changes and checks them.
fn take(tracks: &mut Tracks) {
    let mut held: u64 = tracks.take_levels().iter().map(|(_, changes)| levels(changes)).sum();
    for (_, items) in tracks.take(Bytes::new(1)) {
        let payload: u64 = items.lengths.iter().map(|length| u64::from(*length)).sum();
        assert_eq!(payload, items.payload.len() as u64, "the lengths are those of the items");
        assert!(items.starts.is_sorted(), "the items are in order");
        assert!(
            items.starts.iter().zip(&items.ends).all(|(start, end)| start <= end),
            "an item ends before it starts"
        );
        held += payload;
    }
    assert!(held <= WAITING_MAX.get() + CHANGE_MAX.get(), "{held} bytes at once");
    assert!(!tracks.is_full(), "nothing is left");
}
