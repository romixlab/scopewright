//! Paths of points in a plane, each a list `x, y, x, y`, and what lies between the numbers of a list.

use super::{BLOCK_MAX, SignalError, Work, counted, work};
use ww_si::Count;
use ww_si::units::Item;

type Point = [f64; 2];

fn points(path: &[f64]) -> Result<&[Point], SignalError> {
    let (points, rest) = path.as_chunks::<2>();
    if points.is_empty() || !rest.is_empty() {
        return Err(SignalError::NoPoints);
    }
    if path.iter().all(|of| of.is_finite()) {
        Ok(points)
    } else {
        Err(SignalError::NotFinite)
    }
}

/// How far `a` is from `b`.
fn distance(a: Point, b: Point) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

/// The work of [nearest_points] of `a` points and `b` others.
///
/// # Errors
///
/// [SignalError::TooMuch] for too many pairs.
pub fn pairs_work(a: usize, b: usize) -> Result<Work, SignalError> {
    work(a.saturating_mul(b))
}

/// Which point of `a` and which of `b` are nearest each other, counted from 0: the first pair of several.
///
/// # Errors
///
/// [SignalError::NoPoints] and [SignalError::NotFinite] for a list that is no points.
pub fn nearest_points(a: &[f64], b: &[f64]) -> Result<(usize, usize), SignalError> {
    let (a, b) = (points(a)?, points(b)?);
    let mut best = ((0, 0), f64::MAX);
    for (i, p) in a.iter().enumerate() {
        for (j, q) in b.iter().enumerate() {
            let apart = distance(*p, *q);
            if apart < best.1 {
                best = ((i, j), apart);
            }
        }
    }
    Ok(best.0)
}

/// `count` points along `path`, evenly spaced from its start: a pen that draws it at one speed. The last lies one space
/// before the end, so the points of a closed path go round without a stop.
///
/// # Errors
///
/// [SignalError::NoPoints] and [SignalError::NotFinite] for a list that is no path of two points or more,
/// [SignalError::Outside] for no point, or more numbers than [BLOCK_MAX].
pub fn points_along(path: &[f64], count: Count<Item, i64>) -> Result<Vec<Point>, SignalError> {
    let path = points(path)?;
    let count = counted(count.get(), "points along a path", (1, BLOCK_MAX / 2))?;
    if path.len() < 2 {
        return Err(SignalError::NoPoints);
    }
    let spans: Vec<f64> = path.windows(2).map(|ends| distance(ends[0], ends[1])).collect();
    let step = spans.iter().sum::<f64>() / whole(count);
    let (mut segment, mut before) = (0, 0.0);
    let point = |nth| {
        let along = whole(nth) * step;
        while segment + 1 < spans.len() && before + spans[segment] < along {
            before += spans[segment];
            segment += 1;
        }
        let (from, to, span) = (path[segment], path[segment + 1], spans[segment]);
        let part = if span > 0.0 {
            ((along - before) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        [from[0] + (to[0] - from[0]) * part, from[1] + (to[1] - from[1]) * part]
    };
    Ok((0..count).map(point).collect())
}

/// `steps` numbers from each of `numbers` in a straight line towards the next; the last is held.
///
/// # Errors
///
/// [SignalError::Outside] for no step, or more than [BLOCK_MAX] numbers in all.
pub fn straight_between(numbers: &[f64], steps: i64) -> Result<Vec<f64>, SignalError> {
    let steps = counted(steps, "steps between two numbers", (1, BLOCK_MAX / numbers.len().max(1)))?;
    let next = numbers.iter().skip(1).chain(numbers.last());
    let between = |(from, to): (&f64, &f64)| {
        let (from, across) = (*from, to - from);
        (0..steps).map(move |step| from + across * (whole(step) / whole(steps)))
    };
    Ok(numbers.iter().zip(next).flat_map(between).collect())
}

/// `places`, at most [BLOCK_MAX], as a number to compute with.
#[expect(clippy::cast_precision_loss, reason = "at most a hundred thousand, exact in an f64")]
fn whole(places: usize) -> f64 {
    places as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_points_of_two_lists_and_their_work() {
        let found = nearest_points(&[0.0, 0.0, 5.0, 0.0], &[9.0, 9.0, 6.0, 0.0, 5.0, 1.0]);
        assert_eq!(found, Ok((1, 1)), "the first of two as near");
        assert_eq!(pairs_work(2, 3), Ok(Work::new(1)), "6 pairs");
        assert_eq!(pairs_work(usize::MAX, 2), Err(SignalError::TooMuch));
        assert_eq!(nearest_points(&[0.0], &[0.0, 0.0]), Err(SignalError::NoPoints));
    }

    #[test]
    fn points_along_a_path_are_as_far_from_each_other() {
        let along = points_along(&[0.0, 0.0, 2.0, 0.0, 2.0, 2.0], Count::new(4)).expect("points");
        assert_eq!(along, [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0]]);
        assert_eq!(points_along(&[0.0, 0.0], Count::new(4)), Err(SignalError::NoPoints));
        assert!(points_along(&[0.0, 0.0, 1.0, 1.0], Count::new(50_001)).is_err());
    }

    #[test]
    fn numbers_go_straight_from_one_to_the_next_and_the_last_is_held() {
        assert_eq!(straight_between(&[0.0, 1.0], 2), Ok(vec![0.0, 0.5, 1.0, 1.0]));
        assert_eq!(straight_between(&[], 2), Ok(Vec::new()));
        assert!(straight_between(&[0.0; 1_000], 101).is_err());
    }
}
