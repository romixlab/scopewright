//! Signals with noise: what is taken out, what is told, and up to where the decoder reads without an error.

use crate::made::{Bus, HALF, SCL, SDA, decode, from, lines, to};
use sw_decode_i2c_lines::I2cParams;
use sw_items::lines::LineNoteWhatOwned;
use sw_lines::Levels;
use ww_si::Nanos;

const READ: &str = "0x68 W 75 0F R 71 A5 00 FF";
/// How long after the clock the data of the noisy signals changes: noise moves an edge by up to twice the filter.
const FOLLOWS: i64 = 300;
/// The filter of a new decoder, in ticks.
const FILTER: i64 = 50;

/// Numbers that look random and are the same each time.
struct Dice(u32);

impl Dice {
    fn below(&mut self, end: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        i64::from(self.0) % end.max(1)
    }
}

fn clean() -> Vec<(i64, Levels)> {
    let mut bus = Bus::following(FOLLOWS);
    bus.start();
    bus.bytes(&[to(0x68), 0x75, 0x0F]);
    bus.start();
    bus.bytes(&[from(0x68)]);
    bus.read(&[0x71, 0xA5, 0x00, 0xFF]);
    bus.stop();
    bus.changes
}

/// `changes` as the lines that flip at each tick, without the levels at the begin.
fn flips(changes: &[(i64, Levels)]) -> Vec<(i64, u64)> {
    changes.windows(2).map(|pair| (pair[1].0, pair[0].1.differs(pair[1].1))).collect()
}

/// The lines that rest high and flip as `flips` say, in any order.
fn flipped(mut flips: Vec<(i64, u64)>) -> Vec<(i64, Levels)> {
    flips.sort_unstable();
    let mut changes = vec![(0, Levels::new(0b11, 0))];
    let mut value = 0b11_u64;
    for same in flips.chunk_by(|one, other| one.0 == other.0) {
        let before = value;
        value = same.iter().fold(value, |value, (_, flip)| value ^ flip);
        if value != before {
            changes.push((same[0].0, Levels::new(value, 0)));
        }
    }
    changes
}

/// `changes` with each of `pulses` (when, on which line, how long) put over them.
fn with_pulses(changes: &[(i64, Levels)], pulses: &[(i64, u8, i64)]) -> Vec<(i64, Levels)> {
    let mut all = flips(changes);
    all.extend(pulses.iter().flat_map(|(at, line, lasts)| [(*at, 1_u64 << *line), (at + lasts, 1_u64 << *line)]));
    flipped(all)
}

#[test]
fn a_glitch_on_either_line_changes_nothing_and_is_told() {
    let clean = clean();
    assert_eq!(lines(&clean), [READ]);
    // while the clock is high, in the second byte, off every edge
    let rise = clean.iter().find(|(at, levels)| *at > 40_000 && levels.of(SCL) == Some(true));
    let at = rise.expect("a clock").0 + HALF / 2;
    for (line, name) in [(SCL, "scl"), (SDA, "sda")] {
        let noisy = with_pulses(&clean, &[(at, line, FILTER - 1)]);
        let told = decode(I2cParams::default(), None, &noisy);
        assert_eq!(told.lines(), [READ], "{name}");
        let [note] = told.notes.as_slice() else {
            panic!("one note: {:?}", told.notes)
        };
        let LineNoteWhatOwned::TakenOut { line: of, pulses, shortest } = &note.what else {
            panic!("{note:?}")
        };
        assert_eq!((of.as_str(), pulses.get(), *shortest), (name, 1, Nanos::new(50)));
        let unfiltered = decode(I2cParams { filter: Nanos::new(0) }, None, &noisy);
        assert_ne!(unfiltered.lines(), [READ], "{name}: it does harm without the filter");
        // one as long as the filter counts
        let long = with_pulses(&clean, &[(at, line, FILTER)]);
        assert_ne!(lines(&long), [READ], "{name}");
    }
}

#[test]
fn a_start_or_stop_right_after_the_clock_rose_does_not_count() {
    let mut bus = Bus::new();
    bus.start();
    bus.bytes(&[to(0x50), 0x01]);
    // the data comes late, 40 ns after the clock rose
    bus.set(SCL, Some(false));
    bus.now += HALF;
    bus.set(SCL, Some(true));
    bus.now += 40;
    bus.set(SDA, Some(true));
    bus.now += HALF;
    bus.bits(7, 0x00);
    bus.bit(Some(false));
    bus.stop();
    assert_eq!(lines(&bus.changes), ["0x50 W 01 80"]);
}

#[test]
fn ringing_at_every_edge_counts_each_edge_once() {
    let clean = clean();
    let edges = flips(&clean);
    // it falls back twice after each edge
    let rings = edges.iter().flat_map(|(at, flip)| [10, 22, 40, 48].map(|after: i64| (at + after, *flip)));
    let ringing = flipped(edges.iter().copied().chain(rings).collect());
    assert_eq!(lines(&ringing), [READ]);
}

#[test]
fn edges_that_jitter_by_a_tenth_of_the_half_period_read_well() {
    for seed in 1..=20 {
        let mut dice = Dice(seed);
        let shaken = flips(&clean())
            .into_iter()
            .map(|(at, flip)| (at + dice.below(HALF / 5) - HALF / 10, flip))
            .collect();
        assert_eq!(lines(&flipped(shaken)), [READ], "seed {seed}");
    }
}

#[test]
fn a_filter_shorter_than_a_sample_is_told_and_the_call_still_read() {
    // 10 MHz: the lines as they are each 100 ns
    let clean = clean();
    let sampled = clean.iter().map(|(at, levels)| (at.div_euclid(100) * 100 + 100, *levels));
    let mut lines_sampled = vec![clean[0]];
    lines_sampled.extend(sampled.skip(1));
    let told = decode(I2cParams::default(), Some(100), &lines_sampled);
    assert_eq!(told.lines(), [READ]);
    let what: Vec<_> = told.notes.into_iter().map(|note| note.what).collect();
    assert_eq!(what, [LineNoteWhatOwned::FilterIdle { shortest: Nanos::new(50), sample: Nanos::new(100) }]);
    let fine = decode(I2cParams::default(), Some(10), &clean);
    assert_eq!(fine.notes, []);
}

#[test]
fn lines_sampled_too_slowly_are_told_as_such() {
    let told = decode(I2cParams { filter: Nanos::new(0) }, Some(500), &clean());
    let what: Vec<_> = told.notes.into_iter().map(|note| note.what).collect();
    assert_eq!(what, [LineNoteWhatOwned::TooSlow { sample: Nanos::new(500), bit: Nanos::new(1_250) }]);
}

/// Of 20 noisy signals with a pulse of up to `lasts` ticks on either line in every `every` ticks, how many read right.
fn read_right(lasts: i64, every: i64) -> usize {
    let clean = clean();
    let end = clean.last().expect("changes").0;
    let is_right = |seed: &u32| {
        let mut dice = Dice(*seed);
        let pulse = |nth: i64| {
            let line = if dice.below(2) == 0 { SCL } else { SDA };
            // never up to the next one, which would make one long pulse of two
            (nth * every + 1 + dice.below(every - lasts - 1), line, 1 + dice.below(lasts))
        };
        let pulses: Vec<_> = (0..end / every).map(pulse).collect();
        lines(&with_pulses(&clean, &pulses)) == [READ]
    };
    (1..=20).filter(is_right).count()
}

#[test]
fn it_reads_without_an_error_up_to_pulses_as_long_as_the_filter() {
    let every = 200;
    let right = [1, 10, 25, FILTER - 1].map(|lasts| read_right(lasts, every));
    assert_eq!(right, [20; 4], "of 20 signals");
    // past the filter it breaks: the limit is where it is said to be
    let past = [60, 80, 120, 160].map(|lasts| (lasts, read_right(lasts, every)));
    println!("pulses up to so many ns long, and how many of 20 signals read right: {past:?}");
    assert!(past[3].1 < 20, "{past:?}");
}
