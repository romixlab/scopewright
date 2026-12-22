//! Scene 4's pen: the wordmark's outline as one path walked at constant speed, as the duties of two PWM outputs.
//!
//! The contours follow one another as the font lists them, letter by letter. The pen goes round each one, then on along
//! it to the point nearest the next one, and hops across there: the hops are the gaps between contours. The outputs
//! stay continuous, as a real PWM's do.

use crate::outline::CONTOURS;
use crate::wordmark;
use core::num::NonZeroU32;
use ww_si::Count;
use ww_si::units::Sample;

/// Points of the path a second.
pub(crate) const POINT_RATE: NonZeroU32 = NonZeroU32::new(1_000).expect("above 0");

/// Points of the whole path: 8 s of them.
pub(crate) const POINTS: Count<Sample, u64> = Count::new(8 * POINT_RATE.get() as u64);

/// The duty the outline's left edge sits at; its right edge sits as far from 1.
pub(crate) const DUTY_EDGE: f64 = 0.05;

/// The box the path fits in, as duties: the least x and y, then the greatest.
pub(crate) fn duty_box() -> ([f64; 2], [f64; 2]) {
    let [left, right, bottom, top] = wordmark::bounds().map(f64::from);
    let to_duty = scale(left, right);
    let half = (top - bottom) * to_duty / 2.0;
    ([DUTY_EDGE, 0.5 - half], [1.0 - DUTY_EDGE, 0.5 + half])
}

/// Duty per unit of the outline: its width spans the duties between [DUTY_EDGE] and 1 less it.
fn scale(left: f64, right: f64) -> f64 {
    (1.0 - 2.0 * DUTY_EDGE) / (right - left)
}

/// The path: [POINTS] points evenly spaced along the outline, each the duties of the X and the Y output.
pub(crate) fn path() -> Vec<[f64; 2]> {
    let outline = outline();
    let length: f64 = outline.windows(2).map(|w| distance(w[0], w[1])).sum();
    let [left, right, bottom, top] = wordmark::bounds().map(f64::from);
    let to_duty = scale(left, right);
    let middle = (bottom + top) / 2.0;
    let duty = |[x, y]: [f64; 2]| [DUTY_EDGE + (x - left) * to_duty, 0.5 + (y - middle) * to_duty];
    // 8 000 points, exact in an f64.
    #[expect(clippy::cast_precision_loss, reason = "a count of points below 2^53")]
    let step = length / POINTS.get() as f64;
    let mut out = Vec::with_capacity(usize::try_from(POINTS.get()).expect("8 000 points fit a usize"));
    let (mut segment, mut before) = (0, 0.0);
    for point in 0..POINTS.get() {
        #[expect(clippy::cast_precision_loss, reason = "a count of points below 2^53")]
        let along = point as f64 * step;
        while segment + 2 < outline.len() && before + distance(outline[segment], outline[segment + 1]) < along {
            before += distance(outline[segment], outline[segment + 1]);
            segment += 1;
        }
        let (from, to) = (outline[segment], outline[segment + 1]);
        let span = distance(from, to);
        let part = if span > 0.0 {
            ((along - before) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        out.push(duty([from[0] + (to[0] - from[0]) * part, from[1] + (to[1] - from[1]) * part]));
    }
    out
}

/// The outline as one polyline in the font's units: each contour walked round from where the pen enters it, then on
/// to its point nearest the next contour, where the pen hops across.
fn outline() -> Vec<[f64; 2]> {
    let contours: Vec<Vec<[f64; 2]>> = CONTOURS
        .iter()
        .map(|contour| wordmark::points(contour).map(|p| p.map(f64::from)).collect())
        .collect();
    let mut out = Vec::new();
    let mut entry = 0;
    for (index, contour) in contours.iter().enumerate() {
        let (exit, next) = contours.get(index + 1).map_or((entry, 0), |next| closest(contour, next));
        let n = contour.len();
        out.extend((0..=n + (exit + n - entry) % n).map(|k| contour[(entry + k) % n]));
        entry = next;
    }
    out
}

/// The indexes of the point of `a` and the point of `b` nearest each other.
fn closest(a: &[[f64; 2]], b: &[[f64; 2]]) -> (usize, usize) {
    let mut best = ((0, 0), f64::MAX);
    for (i, &p) in a.iter().enumerate() {
        for (j, &q) in b.iter().enumerate() {
            let d = distance(p, q);
            if d < best.1 {
                best = ((i, j), d);
            }
        }
    }
    best.0
}

/// How far `a` is from `b`.
fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

#[cfg(test)]
mod tests {
    use super::{CONTOURS, POINTS, distance, duty_box, outline, path, wordmark};

    #[test]
    fn the_path_has_its_points_inside_the_box() {
        let path = path();
        let (min, max) = duty_box();
        assert_eq!(path.len() as u64, POINTS.get());
        for (index, [x, y]) in path.iter().enumerate() {
            let inside = (min[0] - 1e-9..=max[0] + 1e-9).contains(x) && (min[1] - 1e-9..=max[1] + 1e-9).contains(y);
            assert!(inside, "point {index} at ({x}, {y}) outside {min:?} to {max:?}");
        }
        assert!(max[1] - min[1] < 0.15, "the word keeps its shape: 7 times as wide as high");
    }

    #[test]
    fn the_pen_moves_at_constant_speed_and_hops_short_between_contours() {
        let path = path();
        let step = distance(path[0], path[1]);
        let most = path.windows(2).map(|w| distance(w[0], w[1])).fold(0.0, f64::max);
        assert!(most <= step * 1.0001, "no step is longer than the pen's: {most} against {step}");
        let outline = outline();
        let mut ends = Vec::new();
        for contour in CONTOURS {
            let points: Vec<[f64; 2]> = wordmark::points(contour).map(|p| p.map(f64::from)).collect();
            ends.push(points);
        }
        let hops = outline.windows(2).filter(|w| !ends.iter().any(|c| c.contains(&w[0]) && c.contains(&w[1])));
        let longest = hops.map(|w| distance(w[0], w[1])).fold(0.0, f64::max);
        assert!(longest < 1_500.0, "the longest hop, from the i's dot to the t, is short: {longest} units");
    }
}
