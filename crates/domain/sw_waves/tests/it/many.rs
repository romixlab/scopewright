//! A long file takes no more memory than a short one.

use std::collections::BTreeSet;
use sw_waves::keep::{Tracks, WAITING_MAX};
use sw_waves::vcd::{Changes, Counts, Head, Pause};
use ww_si::Bytes;

#[global_allocator]
static COUNTING: eventfull_testalloc::Counting = eventfull_testalloc::Counting;

/// The definitions: a counter of 32 bits and its clock.
const HEAD: &str = "$timescale 1 ns $end $var wire 1 ! clk $end $var wire 32 \" n $end $enddefinitions $end\n";
/// How many times the file has, each with two changes.
const TIMES: u64 = 500_000;
/// Times that a piece of the file has.
const TIMES_A_PIECE: u64 = 5_000;
/// The most that reading may hold: the changes that wait, grown to twice their size, and the piece of the file.
const HELD_MAX: i64 = 3 * WAITING_MAX.get() as i64;

/// The times from `first` on that a piece has.
fn piece(first: u64) -> Vec<u8> {
    let text = |time: u64| format!("#{time}\n{}!\nb{time:b} \"\n", time % 2);
    (first..first + TIMES_A_PIECE).map(text).collect::<String>().into_bytes()
}

#[test]
fn a_million_changes_take_a_bounded_amount_of_memory() {
    let before = eventfull_testalloc::live_bytes();
    let mut head = Head::new(BTreeSet::new());
    assert!(head.feed(HEAD.as_bytes().to_vec(), false).expect("it reads"));
    let step = head.step().expect("it says one");
    let at = head.at();
    let mut tracks = Tracks::new(head.signals(), step);
    let mut changes = Changes::new(head.into_signals(), step, at);
    let (mut time, mut items, mut held, mut bytes) = (0, 0, 0, 0);
    loop {
        match changes.read(&mut tracks) {
            Pause::Piece => {
                let piece = piece(time);
                bytes += piece.len() as i64;
                time += TIMES_A_PIECE;
                changes.feed(piece, time >= TIMES);
            }
            // the app is given the items only here, so they pile up as far as they may
            Pause::Full => {
                held = held.max(eventfull_testalloc::live_bytes() - before);
                items += taken(&mut tracks);
            }
            Pause::End => break,
        }
    }
    items += taken(&mut tracks);
    assert_eq!(items, 2 * TIMES, "every change is there");
    assert_eq!(changes.counts(), &Counts::default());
    assert!(held > 0, "the items piled up at least once");
    assert!(held <= HELD_MAX, "{held} bytes are held at once");
    assert!(HELD_MAX < bytes, "the file of {bytes} bytes is larger than what may be held");
}

/// Takes all changes of `tracks` and says how many there were. None is an item, as the file counts whole nanoseconds.
fn taken(tracks: &mut Tracks) -> u64 {
    assert!(tracks.take(Bytes::new(1)).is_empty(), "the signals are one bank");
    tracks.take_levels().iter().map(|(_, changes)| changes.count().get()).sum()
}
