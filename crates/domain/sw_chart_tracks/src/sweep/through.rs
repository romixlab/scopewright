//! The circles of a Smith chart through one point: its standing wave ratio, its resistance and its reactance.

use core::f64::consts::{FRAC_PI_2, TAU};
use ve_chart::{Dash, Layer, Look, Mark, Role, Series, Smith, Unit};

/// Steps a circle is drawn in.
const STEPS: usize = 128;
/// The reflection of an open end, where all circles of resistance and reactance meet.
const OPEN: [f64; 2] = [1.0, 0.0];

/// The circles through the reflection `gamma`; numbers in ohms where the middle is `reference` ohms. None of resistance and
/// reactance where more comes back than goes in: they lie outside of the chart.
pub(super) fn circles_through(gamma: [f64; 2], reference: Option<f64>) -> Vec<Layer> {
    let size = gamma[0].hypot(gamma[1]);
    if !size.is_finite() || size >= 1.0 {
        return Vec::new();
    }
    let [r, x] = Smith::impedance(gamma);
    let (unit, by) = reference.map_or((Unit::none(), 1.0), |ohms| (Unit::new("Ω"), ohms));
    let circles = [
        (
            format!("SWR {}", Unit::none().text(short((1.0 + size) / (1.0 - size)))),
            about_middle(size),
            Dash::Dotted,
        ),
        (format!("R {}", unit.text(short(r * by))), of_resistance(r), Dash::Solid),
        (format!("X {}", unit.text(short(x * by))), of_reactance(x), Dash::Dashed),
    ];
    let layer = |(name, points, dash): (String, Vec<[f64; 2]>, Dash)| {
        let (x, y): (Vec<f64>, Vec<f64>) = points.into_iter().map(|[x, y]| (x, y)).unzip();
        let look = Look::role(Role::Outline).width(1.0).dash(dash).unnamed();
        Some(Layer::new(name, Mark::Line(Series::new(x, y).ok()?), look))
    };
    circles.into_iter().filter_map(layer).collect()
}

/// `value` to four digits.
fn short(value: f64) -> f64 {
    if value == 0.0 {
        return 0.0;
    }
    let scale = libm::exp10(3.0 - libm::floor(libm::log10(value.abs())));
    let rounded = (value * scale).round() / scale;
    if rounded.is_finite() { rounded } else { value }
}

// spirit-level: allow(exact-units-plain-number) a step of a plain range, made a share of the way at once
/// How far step `n` is, from 0 to 1.
fn share(n: usize) -> f64 {
    n as f64 / STEPS as f64
}

/// The circle of `radius` about the middle.
fn about_middle(radius: f64) -> Vec<[f64; 2]> {
    let point = |n| {
        let turn = TAU * share(n);
        [radius * libm::cos(turn), radius * libm::sin(turn)]
    };
    (0..=STEPS).map(point).collect()
}

/// All reflections of the resistance `r`, in parts of the reference.
fn of_resistance(r: f64) -> Vec<[f64; 2]> {
    // with x = (1 + r)·tan the steps along the circle are even
    let point = |n| Smith::reflection([r, (1.0 + r) * libm::tan(FRAC_PI_2 * (2.0 * share(n) - 1.0))]);
    let inner = (1..STEPS).map(point);
    core::iter::once(OPEN).chain(inner).chain([OPEN]).collect()
}

/// All reflections of the reactance `x` with a resistance from 0 up, in parts of the reference.
fn of_reactance(x: f64) -> Vec<[f64; 2]> {
    if x == 0.0 {
        return vec![[-1.0, 0.0], OPEN];
    }
    // with 1 + r = |x|·tan the steps along the arc are even; it begins at the rim, where r is 0
    let from = libm::atan(1.0 / x.abs());
    let point = |n| Smith::reflection([(x.abs() * libm::tan(from + (FRAC_PI_2 - from) * share(n)) - 1.0).max(0.0), x]);
    (0..STEPS).map(point).chain([OPEN]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_circle_goes_through_the_point_and_stays_on_the_chart() {
        for gamma in [[0.3, 0.4], [-0.7, -0.1], [0.9, 0.05], [0.2, 0.0], [0.0, 0.0]] {
            let circles = circles_through(gamma, Some(50.0));
            assert_eq!(circles.len(), 3);
            for circle in circles {
                let Mark::Line(line) = &circle.mark else { panic!("a line") };
                let points: Vec<[f64; 2]> = (0..line.len()).map(|n| line.point(n)).collect();
                assert!(points.iter().all(|[x, y]| x.hypot(*y) < 1.0 + 1e-9), "{}", circle.name);
                // how near the chords come to it
                let near = points.windows(2).map(|ends| distance(gamma, [ends[0], ends[1]])).fold(f64::MAX, f64::min);
                assert!(near < 1e-3, "{} passes {gamma:?} at {near}", circle.name);
            }
        }
        assert!(circles_through([0.8, 0.8], None).is_empty());
    }

    #[test]
    fn a_circle_is_named_by_its_value() {
        // 25 + 25j ohms about 50
        let names: Vec<String> = circles_through(Smith::reflection([0.5, 0.5]), Some(50.0))
            .into_iter()
            .map(|layer| layer.name)
            .collect();
        assert!(names[0].starts_with("SWR 2.6"), "{names:?}");
        assert!(names[1].starts_with("R 25") && names[2].starts_with("X 25"), "{names:?}");
    }

    /// From `point` to the chord between `ends`.
    fn distance([x, y]: [f64; 2], [a, b]: [[f64; 2]; 2]) -> f64 {
        let along = [b[0] - a[0], b[1] - a[1]];
        let length = along[0].mul_add(along[0], along[1] * along[1]);
        let share = if length > 0.0 {
            (((x - a[0]) * along[0] + (y - a[1]) * along[1]) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (x - a[0] - share * along[0]).hypot(y - a[1] - share * along[1])
    }
}
