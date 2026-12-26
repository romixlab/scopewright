//! The grid the frames of an export stand on (FILE-16).

use super::Piece;
use ww_si::Count;
use ww_si::exact_units::Ratio64;
use ww_si::units::Frame;

/// The grid of frames: where frame 0 stands and how far apart they are.
pub(super) struct Grid {
    /// The tick of frame 0.
    pub(super) first: i64,
    /// The ticks from a frame to the next.
    period: Ratio64,
}

impl Grid {
    /// The grid of `period` through the sample at `tick`, its frame 0 the first one at or after `start`, else `tick`.
    pub(super) fn of(period: Ratio64, start: Option<i64>, tick: i64) -> Option<Self> {
        let (num, den) = whole(period);
        if num == 0 {
            return None;
        }
        // A sample's tick is its place rounded down: it stands before `tick + 1`.
        let before = start.map_or(0, |start| ((i128::from(tick) + 1 - i128::from(start)) * den - 1).div_euclid(num));
        let first = i64::try_from(i128::from(tick) - before * num / den).ok()?;
        Some(Self { first, period })
    }

    /// Sets the frame of each of `pieces`, which are in time's order; the frames up to the end of the last.
    pub(super) fn place(&self, pieces: &mut [Piece]) -> Count<Frame, u64> {
        let (num, den) = whole(self.period);
        let mut end = 0;
        for piece in pieces {
            let ticks = i128::from(piece.samples.start.0) - i128::from(self.first);
            let nearest = (ticks * den * 2 + num).div_euclid(num * 2);
            // A grid that drifted by under a frame never takes a sample's place from another.
            piece.at = u64::try_from(nearest).unwrap_or(0).max(end);
            end = piece.at.saturating_add(piece.samples.len);
        }
        Count::new(end)
    }

    /// How many frames stand before `tick`, each at its place rounded down, as a sample's tick is.
    pub(super) fn frames_before(&self, tick: i64) -> Count<Frame, u64> {
        let (num, den) = whole(self.period);
        let last = i128::from(tick) - 1 - i128::from(self.first);
        if last < 0 {
            return Count::new(0);
        }
        Count::new(u64::try_from((last * den).div_euclid(num) + 1).unwrap_or(u64::MAX))
    }
}

/// `period` as whole numbers wide enough to multiply ticks by.
fn whole(period: Ratio64) -> (i128, i128) {
    let (num, den) = period.parts();
    (i128::from(num), i128::from(den))
}
