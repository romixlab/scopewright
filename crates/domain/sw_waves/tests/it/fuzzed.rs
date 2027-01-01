//! Any bytes as a VCD file, for the fuzz target `vcd`, the replay of its corpus and the other tests.

use std::collections::BTreeSet;
use sw_waves::keep::{Keep, LevelChanges, Tracks, Value, WAITING_MAX};
use sw_waves::vcd::{Changes, Counts, Head, HeadError, Kind, Moment, Pause, SIGNALS_MAX, Signals};
use ww_si::Bytes;
use ww_tape::bank::BANK_SIGNALS_MAX;

/// More than the items that one change makes: those of every signal that ends with the file.
const CHANGE_MAX: Bytes<u64> = Bytes::new(SIGNALS_MAX as u64 * 4 << 10);

/// Writes the items as the app does, and checks what comes against what a reader of a file promises.
struct Checked {
    kinds: Vec<Kind>,
    tracks: Tracks,
    last: Moment,
    changes: u64,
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

/// Reads `file` in pieces of `size` bytes and says how many changes it has and what was wrong with them.
///
/// # Errors
///
/// Its definitions do not read.
///
/// # Panics
///
/// When the reader stands still, holds more than it may or breaks the order of the items: what the fuzzer looks for.
pub fn read(file: &[u8], size: usize) -> Result<(u64, Counts), HeadError> {
    let (head, at) = head(file, size)?;
    let step = head.step().unwrap_or_default();
    let signals: Signals = head.into_signals();
    let most = if step.is_fine() { SIGNALS_MAX } else { BANK_SIGNALS_MAX };
    assert!(signals.taken().len() <= most, "{} signals", signals.taken().len());
    let mut keep = Checked {
        kinds: signals.taken().iter().map(|signal| signal.kind).collect(),
        tracks: Tracks::new(&signals, step),
        last: Moment::ZERO,
        changes: 0,
    };
    let mut changes = Changes::new(signals, step, Bytes::new(at as u64));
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
    Ok((keep.changes, changes.counts().clone()))
}

/// Reads the definitions of `file`, and says where they end.
fn head(file: &[u8], size: usize) -> Result<(Head, usize), HeadError> {
    let mut head = Head::new(BTreeSet::new());
    let mut left = file;
    loop {
        let (piece, rest) = left.split_at(size.min(left.len()));
        left = rest;
        if head.feed(piece.to_vec(), rest.is_empty())? {
            let at = usize::try_from(head.at().get()).expect("a place in the file");
            return Ok((head, at));
        }
    }
}

/// Checks the changes of the bank and says how many bytes their planes have.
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
    let mut held = levels(&tracks.take_levels());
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
