//! Signals with noise: what is taken out, what is told, and up to where the decoder reads without an error.

use crate::made::{BIT, START, decode, params, sent};
use sw_decode_uart_lines::UartParams;
use sw_items::lines::LineNoteWhatOwned;
use sw_lines::Levels;
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

const BYTES: [u8; 12] = [0x00, 0xFF, 0x55, 0xAA, 0x9F, 0x01, 0x80, 0x7E, 0x33, 0xC3, 0x10, 0xEF];

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: i64) -> i64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        i64::try_from(self.0 >> 33).expect("31 bits") % end.max(1)
    }
}

fn clean() -> Vec<(i64, Levels)> {
    sent(params(), &BYTES)
}

/// `changes` with each pulse of `pulses` (when, how long) put over them: each edge of either turns the line over.
fn with_pulses(changes: &[(i64, Levels)], pulses: &[(i64, i64)]) -> Vec<(i64, Levels)> {
    let mut edges: Vec<i64> = changes[1..].iter().map(|(at, _)| *at).collect();
    edges.extend(pulses.iter().flat_map(|(at, lasts)| [*at, at + lasts]));
    edges.sort_unstable();
    let mut noisy = vec![changes[0]];
    let mut value = changes[0].1.value();
    for same in edges.chunk_by(|one, other| one == other) {
        // two edges at once are none
        if same.len() % 2 == 1 {
            value ^= 1;
            noisy.push((same[0], Levels::new(value, 0)));
        }
    }
    noisy
}

#[test]
fn a_glitch_in_any_place_changes_nothing_and_is_told() {
    let clean = clean();
    for place in 0..100 {
        // through the third character, off every edge
        let at = START + 20 * BIT + place * BIT / 10 + 25;
        let told = decode(params(), None, &with_pulses(&clean, &[(at, 40)]));
        assert_eq!(told.bytes().as_deref(), Some(&BYTES[..]), "at {at}");
        let expected = LineNoteWhatOwned::TakenOut {
            line: MaxLen::new("rx".to_owned()).expect("a short name"),
            pulses: Count::new(1),
            shortest: Nanos::new(125),
        };
        assert_eq!(told.notes, [expected], "at {at}");
    }
}

#[test]
fn the_majority_outvotes_a_glitch_without_the_filter() {
    let every = UartParams { filter: Some(Nanos::new(0)), ..params() };
    // in the middle of each bit of the third character
    let pulses: Vec<_> = (20..30).map(|nth| (START + nth * BIT + BIT / 2 - 60, 120)).collect();
    let told = decode(every, None, &with_pulses(&clean(), &pulses));
    assert_eq!(told.bytes().as_deref(), Some(&BYTES[..]));
    assert!(told.notes.is_empty(), "nothing was taken out: {:?}", told.notes);
}

#[test]
fn ringing_at_every_edge_changes_nothing() {
    let clean = clean();
    let pulses: Vec<_> = clean[1..].iter().flat_map(|(at, _)| [(at + 30, 40), (at + 110, 30)]).collect();
    assert_eq!(decode(params(), None, &with_pulses(&clean, &pulses)).bytes().as_deref(), Some(&BYTES[..]));
}

#[test]
fn edges_that_jitter_by_a_tenth_of_a_bit_read_well() {
    for seed in 1..=20 {
        let mut dice = Dice(seed);
        let shaken: Vec<_> = clean()
            .into_iter()
            .map(|(at, levels)| (if at == 0 { 0 } else { at + dice.below(BIT / 5) - BIT / 10 }, levels))
            .collect();
        assert_eq!(decode(params(), None, &shaken).bytes().as_deref(), Some(&BYTES[..]), "seed {seed}");
    }
}

#[test]
fn a_line_sampled_too_slowly_is_told_as_such() {
    let slow = |sampled| {
        let mut notes = decode(params(), Some(sampled), &clean()).notes;
        notes.retain(|note| matches!(note, LineNoteWhatOwned::TooSlow { .. }));
        notes
    };
    assert_eq!(slow(250), []);
    assert_eq!(slow(251), [LineNoteWhatOwned::TooSlow { sample: Nanos::new(251), bit: Nanos::new(1_000) }]);
}

/// Of 20 noisy signals with a pulse of up to `longest` ticks in each bit, how many read right.
fn read_right(longest: i64) -> usize {
    let clean = clean();
    let end = clean.last().expect("changes").0;
    let is_right = |seed: &u64| {
        let mut dice = Dice(*seed);
        let pulses: Vec<_> = (0..end / BIT)
            .map(|nth| (nth * BIT + 1 + dice.below(BIT - longest), 1 + dice.below(longest)))
            .collect();
        let told = decode(params(), None, &with_pulses(&clean, &pulses));
        told.bytes().as_deref() == Some(&BYTES[..])
    };
    (1..=20).filter(is_right).count()
}

#[test]
fn it_reads_without_an_error_up_to_pulses_of_an_eighth_of_a_bit() {
    let right = [20, 60, 100, 124].map(read_right);
    assert_eq!(right, [20; 4], "of 20 signals, a pulse in each bit");
    for longest in (150..=900).step_by(50) {
        eprintln!("pulses of up to {longest} thousandths of a bit: {} of 20 signals read right", read_right(longest));
    }
    assert!(read_right(900) < 20, "past the filter and the majority it breaks");
}
