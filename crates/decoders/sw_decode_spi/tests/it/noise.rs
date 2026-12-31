//! Signals with noise: what is taken out, what is told, and up to where the decoder reads without an error.

use crate::made::{ALL, Bus, CS, HALF, MISO, MOSI, SCK, Told, decode};
use sw_decode_spi::{LineFilter, SpiMode, SpiParams};
use sw_items::lines::LineNoteWhatOwned;
use sw_lines::Levels;
use ww_si::{Count, Nanos};

const OUT: [u8; 8] = [0x9F, 0x00, 0xA5, 0x5A, 0xFF, 0x12, 0x34, 0x80];
const BACK: [u8; 8] = [0x00, 0xEF, 0x40, 0x18, 0x7E, 0x81, 0xC3, 0x01];
const READ: &str = "out 9F 00 A5 5A FF 12 34 80, in 00 EF 40 18 7E 81 C3 01";

/// Numbers that look random and are the same each time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: i64) -> i64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        i64::try_from(self.0 >> 33).expect("31 bits") % end.max(1)
    }
}

fn clean() -> Vec<(i64, Levels)> {
    let mut bus = Bus::new(SpiMode::Mode0);
    bus.select(true);
    bus.bytes(&OUT, &BACK);
    bus.select(false);
    bus.changes
}

/// `changes` with each pulse of `pulses` (when, on which line, how long) put over them.
fn with_pulses(changes: &[(i64, Levels)], pulses: &[(i64, u8, i64)]) -> Vec<(i64, Levels)> {
    let mut ticks: Vec<i64> = changes.iter().map(|(at, _)| *at).collect();
    ticks.extend(pulses.iter().flat_map(|(at, _, lasts)| [*at, at + lasts]));
    ticks.sort_unstable();
    ticks.dedup();
    let level_at = |tick: i64| {
        let last = changes.partition_point(|(at, _)| *at <= tick) - 1;
        let hit = pulses.iter().filter(|(at, _, lasts)| (*at..at + lasts).contains(&tick));
        let flips = hit.fold(0_u64, |flips, (_, line, _)| flips | (1 << line));
        Levels::new(changes[last].1.value() ^ flips, 0)
    };
    let mut noisy: Vec<(i64, Levels)> = Vec::new();
    for tick in ticks {
        let levels = level_at(tick);
        if noisy.last().is_none_or(|(_, last)| *last != levels) {
            noisy.push((tick, levels));
        }
    }
    noisy
}

fn taken_out(told: &Told) -> Vec<(String, Count<ww_si::units::Item, u64>)> {
    let notes = told.notes.iter().filter_map(|note| match &note.what {
        LineNoteWhatOwned::TakenOut { line, pulses, .. } => Some((line.as_str().to_owned(), *pulses)),
        _ => None,
    });
    notes.collect()
}

#[test]
fn a_glitch_on_any_line_changes_no_word_and_is_told() {
    let clean = clean();
    for (line, name) in [(CS, "cs"), (SCK, "sck"), (MOSI, "mosi"), (MISO, "miso")] {
        // in the middle of the second byte, off every edge
        let told = decode(SpiParams::default(), (ALL, None), &with_pulses(&clean, &[(3_430, line, 5)]));
        assert_eq!(told.lines(), [READ], "{name}");
        assert_eq!(taken_out(&told), [(name.to_owned(), Count::new(1))]);
        let marked: Vec<bool> = told.transfers[0].words.iter().map(|word| word.glitched).collect();
        assert_eq!(marked, [false, true, false, false, false, false, false, false], "{name}");
    }
}

#[test]
fn without_the_filter_the_same_glitch_breaks_the_words() {
    let noisy = with_pulses(&clean(), &[(3_430, SCK, 5)]);
    let told = decode(SpiParams { filter: LineFilter::Off, ..SpiParams::default() }, (ALL, None), &noisy);
    assert_ne!(told.lines(), [READ]);
    let set = LineFilter::Shorter(Nanos::new(6));
    assert_eq!(decode(SpiParams { filter: set, ..SpiParams::default() }, (ALL, None), &noisy).lines(), [READ]);
}

#[test]
fn ringing_at_every_edge_counts_each_edge_once() {
    let clean = clean();
    let mut before = clean[0].1;
    let mut pulses = Vec::new();
    for (at, levels) in &clean[1..] {
        for line in (0..4).filter(|line| (before.differs(*levels) >> line) & 1 == 1) {
            // it falls back once after the edge
            pulses.push((at + 3, line, 4));
        }
        before = *levels;
    }
    let told = decode(SpiParams::default(), (ALL, None), &with_pulses(&clean, &pulses));
    assert_eq!(told.lines(), [READ]);
}

#[test]
fn edges_that_jitter_by_a_fifth_of_the_half_period_read_well() {
    let mut dice = Dice(7);
    let mut last = 0;
    let shaken: Vec<_> = clean()
        .into_iter()
        .map(|(at, levels)| {
            last = (at + dice.below(2 * HALF / 5) - HALF / 5).max(last + 1);
            (last, levels)
        })
        .collect();
    assert_eq!(decode(SpiParams::default(), (ALL, None), &shaken).lines(), [READ]);
}

#[test]
fn a_clock_that_gets_faster_from_one_transfer_to_the_next_is_not_taken_for_noise() {
    let slow = clean();
    let end = slow.last().expect("changes").0 + 50_000;
    // 20 times faster: its half period is shorter than the filter of the slow one
    let fast = slow.iter().skip(1).map(|(at, levels)| (end + at / 20, *levels));
    let both: Vec<_> = slow.iter().copied().chain(fast).collect();
    assert_eq!(decode(SpiParams::default(), (ALL, None), &both).lines(), [READ, READ]);
}

#[test]
fn lines_sampled_too_slowly_are_told_as_such() {
    let slow = |sampled| {
        let told = decode(SpiParams::default(), (ALL, Some(sampled)), &clean());
        let told: Vec<_> = told.notes.into_iter().map(|note| note.what).collect();
        told
    };
    assert_eq!(slow(25), []);
    assert_eq!(slow(26), [LineNoteWhatOwned::TooSlow { sample: Nanos::new(26), bit: Nanos::new(100) }]);
}

/// Of 20 noisy signals with a pulse of `lasts` ticks on a line in every `every` ticks, how many read right.
fn read_right(lasts: i64, every: i64) -> usize {
    let clean = clean();
    let end = clean.last().expect("changes").0;
    let is_right = |seed: &u64| {
        let mut dice = Dice(*seed);
        let pulses: Vec<_> = (0..end / every)
            .map(|nth| {
                let line = u8::try_from(dice.below(4)).expect("small");
                (nth * every + dice.below(every - lasts), line, 1 + dice.below(lasts))
            })
            .collect();
        let told = decode(SpiParams::default(), (ALL, None), &with_pulses(&clean, &pulses));
        told.lines() == [READ]
    };
    (1..=20).filter(is_right).count()
}

#[test]
fn it_reads_without_an_error_up_to_pulses_of_an_eighth_of_the_half_period() {
    // a pulse in each half period on average, and up to 11 % of one long
    let right = [1, 5, 8, 11].map(|lasts| read_right(lasts, HALF));
    assert_eq!(right, [20; 4], "of 20 signals");
    // past the filter it breaks: the limit is where it is said to be
    assert!(read_right(20, HALF) < 20);
}
