//! Scene 1's samples: the word on 8 bit lanes, one lane per row of the font, the zoom column holding the word again.
//!
//! A column of the word lasts as long at every level: 7 samples at the deepest, 76 times that at each level above.
//! The zoom column of each level but the deepest holds the whole word of the level below; every other lit column is
//! plain high.

use crate::font::{COLUMNS, WORD_COLUMNS, ZOOM_COLUMN};
use core::num::NonZeroU32;
use ww_si::Count;
use ww_si::units::Sample;

/// Samples a second on each bit lane: the deepest level's columns are 7 samples, 14 µs.
pub const SAMPLE_CLOCK: NonZeroU32 = NonZeroU32::new(500_000).expect("above 0");

/// Levels of the word inside the zoom column, the outermost one counted.
const LEVELS: u32 = 3;

/// Samples of one column at the deepest level.
const DEEPEST_COLUMN: Count<Sample, u64> = Count::new(7);

/// Samples of one column at the outermost level: 40 432, about 81 ms.
const TOP_COLUMN: Count<Sample, u64> = Count::new(DEEPEST_COLUMN.get() * (WORD_COLUMNS as u64).pow(LEVELS - 1));

/// Samples of the whole word: 3 072 832, about 6.1 s.
pub const WORD_SAMPLES: Count<Sample, u64> = Count::new(TOP_COLUMN.get() * WORD_COLUMNS as u64);

/// The zoom column of the word at `level`, 0 the outermost, up to the level above the deepest: its first sample and
/// its samples. It holds the whole word of the level below.
///
/// # Panics
///
/// When `level` is the deepest or past it: the deepest word holds no smaller one.
pub fn zoom_column(level: u32) -> (Count<Sample, u64>, Count<Sample, u64>) {
    assert!(level + 1 < LEVELS, "the deepest word holds no smaller one");
    let (mut start, mut column) = (0, TOP_COLUMN.get());
    for _ in 0..level {
        start += ZOOM_COLUMN as u64 * column;
        column /= WORD_COLUMNS as u64;
    }
    (Count::new(start + ZOOM_COLUMN as u64 * column), Count::new(column))
}

/// The samples the deep zoom ends on: the deepest word's columns `from`, up to not including `to`, 7 samples each.
///
/// # Panics
///
/// When the columns are none or run past the word.
pub fn deepest_columns(from: usize, to: usize) -> (Count<Sample, u64>, Count<Sample, u64>) {
    assert!(from < to, "at least one column");
    assert!(to <= WORD_COLUMNS, "columns of the word");
    let (start, _) = zoom_column(LEVELS - 2);
    let first = start.get() + from as u64 * DEEPEST_COLUMN.get();
    (Count::new(first), Count::new((to - from) as u64 * DEEPEST_COLUMN.get()))
}

/// The 8 lanes at sample `at` of the word, bit `r` for the lane of row `r`; all dark past the word's end.
pub fn lanes_at(at: Count<Sample, u64>) -> u8 {
    if at.get() >= WORD_SAMPLES.get() {
        return 0;
    }
    let mut column = TOP_COLUMN.get();
    let mut into = at.get();
    let mut lit = u8::MAX;
    for _ in 0..LEVELS {
        let index = usize::try_from(into / column).expect("a column of the word is below 76");
        lit &= COLUMNS[index];
        if index != ZOOM_COLUMN || column == DEEPEST_COLUMN.get() {
            return lit;
        }
        into %= column;
        column /= WORD_COLUMNS as u64;
    }
    lit
}

/// Appends the frames of the samples from `from` up to, not including, `to` to `out`: 8 values a frame, the top row's
/// lane first, as a bool series of 8 channels takes them.
pub fn push_frames(from: Count<Sample, u64>, to: Count<Sample, u64>, out: &mut Vec<bool>) {
    for at in from.get()..to.get() {
        let lit = lanes_at(Count::new(at));
        out.extend((0..crate::font::ROWS).map(|row| lit & (1 << row) != 0));
    }
}

#[cfg(test)]
mod tests {
    use super::{DEEPEST_COLUMN, LEVELS, TOP_COLUMN, WORD_SAMPLES, lanes_at};
    use crate::font::{COLUMNS, WORD_COLUMNS, ZOOM_COLUMN};
    use ww_si::Count;

    /// The lanes at the middle of each column of the word that starts at `start` and whose columns last `column`.
    fn word_at(start: u64, column: u64) -> Vec<u8> {
        (0..WORD_COLUMNS as u64).map(|c| lanes_at(Count::new(start + c * column + column / 2))).collect()
    }

    #[test]
    fn every_column_but_the_zoom_column_is_plain_at_the_outer_level() {
        let drawn = word_at(0, TOP_COLUMN.get());
        for (index, (got, want)) in drawn.iter().zip(COLUMNS).enumerate() {
            if index != ZOOM_COLUMN {
                assert_eq!(*got, want, "column {index}");
            }
        }
        let column = TOP_COLUMN.get();
        let start = 3 * column;
        assert!(
            (start..start + column).all(|at| lanes_at(Count::new(at)) == COLUMNS[3]),
            "a plain column holds still"
        );
    }

    #[test]
    fn the_zoom_column_holds_the_word_again_twice_down_to_seven_samples() {
        let mut start = 0;
        let mut column = TOP_COLUMN.get();
        for level in 1..LEVELS {
            start += ZOOM_COLUMN as u64 * column;
            column /= WORD_COLUMNS as u64;
            let drawn = word_at(start, column);
            for (index, (got, want)) in drawn.iter().zip(COLUMNS).enumerate() {
                if index != ZOOM_COLUMN || level + 1 == LEVELS {
                    assert_eq!(*got, want, "level {level}, column {index}");
                }
            }
        }
        assert_eq!(column, DEEPEST_COLUMN.get(), "the deepest columns are 7 samples");
    }

    #[test]
    fn past_the_word_every_lane_is_dark() {
        assert_eq!(lanes_at(WORD_SAMPLES), 0);
        assert_eq!(WORD_SAMPLES.get(), 3_072_832);
    }
}
