//! The lines of a file that comes in pieces, and what is told of those that do not read.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use sw_can::log::{LineCutter, LineFault, LostLines};
use ww_si::Index;

/// The lines of `file` with their numbers, read in pieces of `size`.
fn cut(file: &[u8], size: usize) -> Vec<(u64, Vec<u8>)> {
    let (mut cutter, mut lines) = (LineCutter::default(), Vec::new());
    for piece in file.chunks(size) {
        cutter.feed(piece, |number, line| lines.push((number.get(), line.to_vec())));
    }
    cutter.end(|number, line| lines.push((number.get(), line.to_vec())));
    lines
}

#[test]
fn the_lines_are_the_same_in_pieces_of_any_size() {
    let file = b"one\n\nthree\r\nfour";
    let whole = cut(file, file.len());
    let expected: [(u64, &[u8]); 4] = [(0, b"one"), (1, b""), (2, b"three\r"), (3, b"four")];
    assert_eq!(whole, expected.map(|(number, line)| (number, line.to_vec())));
    for size in 1..file.len() {
        assert_eq!(cut(file, size), whole, "in pieces of {size}");
    }
    assert_eq!(cut(b"one\n", 2).len(), 1, "a line feed at the end begins no line");
}

#[test]
fn a_line_without_an_end_is_held_to_its_limit() {
    let lines = cut(&[b'1'; 100_000], 700);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].1.len(), 1_025, "a byte more than a line may have, so that it is refused");
}

#[test]
fn a_lost_line_is_told_by_its_number_and_those_past_the_limit_are_counted() {
    let mut lost = LostLines::default();
    assert!(lost.clone().sentences().is_empty());
    lost.add(Index::new(6), LineFault::Data);
    assert_eq!(lost.clone().sentences(), ["Line 7 is left out: its data does not read."]);
    for number in 7..30 {
        lost.add(Index::new(number), LineFault::Time);
    }
    let told = lost.sentences();
    assert_eq!(told.len(), 21);
    assert_eq!(told[19], "Line 26 is left out: its time does not read.");
    assert_eq!(told[20], "After those, 4 lines are left out too, as they do not read.");
}
