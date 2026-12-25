//! The part of an axis that is shown, as the wheel and a drag change it.

use eventfull_dataset_view::{ValueAxis, ValueRange};

/// The narrowest part of an axis that a zoom shows, as a share of all of it on its scale.
const NARROWEST: f64 = 1e-6;
/// A part so near to all of an axis is all of it.
const ALL_BUT: f64 = 1e-9;

/// The range of `axis` once it is drawn `by` times as large about the place `at` points from its low end. None shows
/// `whole`, all of the axis.
pub(super) fn zoomed(axis: &ValueAxis, whole: ValueRange, at: f64, by: f64) -> Option<ValueRange> {
    let ends = (axis.value(at - at / by), axis.value(at + (axis.len_px - at) / by));
    within(axis, whole, ends)
}

/// The range of `axis` once what it shows is moved `by` points towards its high end; it stops at the ends of `whole`.
pub(super) fn moved(axis: &ValueAxis, whole: ValueRange, by: f64) -> Option<ValueRange> {
    within(axis, whole, (axis.value(-by), axis.value(axis.len_px - by)))
}

/// The range from `low` to `high`, moved into `whole`. Too narrow a one leaves the axis as it is.
fn within(axis: &ValueAxis, whole: ValueRange, (low, high): (f64, f64)) -> Option<ValueRange> {
    let all = ValueAxis::new(axis.scale, whole, 1.0)?;
    let (low, high) = (all.share(low)?, all.share(high)?);
    let width = high - low;
    if !width.is_finite() || width < NARROWEST {
        return Some(axis.range);
    }
    if width >= 1.0 - ALL_BUT {
        return None;
    }
    let low = low.clamp(0.0, 1.0 - width);
    ValueRange::new(all.value(low), all.value(low + width))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset_view::Scale;

    fn axis(scale: Scale, (lo, hi): (f64, f64)) -> (ValueAxis, ValueRange) {
        let range = ValueRange::new(lo, hi).expect("two ends");
        (ValueAxis::new(scale, range, 100.0).expect("an axis"), range)
    }

    #[test]
    fn a_zoom_keeps_the_value_under_the_pointer() {
        for (scale, ends) in [(Scale::Linear, (-5.0, 15.0)), (Scale::Log, (1.0, 1e4))] {
            let (before, whole) = axis(scale, ends);
            let range = zoomed(&before, whole, 25.0, 2.0).expect("a part");
            let after = ValueAxis::new(scale, range, 100.0).expect("an axis");
            assert!((after.value(25.0) - before.value(25.0)).abs() < 1e-9);
            assert_eq!(zoomed(&after, whole, 25.0, 0.1), None, "far enough out it shows all");
        }
    }

    #[test]
    fn a_move_stops_at_the_end_and_keeps_its_width() {
        let (_, whole) = axis(Scale::Linear, (0.0, 100.0));
        let (part, _) = axis(Scale::Linear, (40.0, 60.0));
        let near = |range: Option<ValueRange>, (lo, hi): (f64, f64)| {
            let range = range.expect("a part");
            assert!((range.lo - lo).abs() < 1e-9 && (range.hi - hi).abs() < 1e-9, "{range:?}");
        };
        near(moved(&part, whole, 50.0), (30.0, 50.0));
        near(moved(&part, whole, 1_000.0), (0.0, 20.0));
        near(moved(&part, whole, -1_000.0), (80.0, 100.0));
    }

    #[test]
    fn a_zoom_ends_before_the_axis_has_no_width() {
        let (mut axis, whole) = axis(Scale::Linear, (0.0, 1.0));
        for _ in 0..200 {
            let range = zoomed(&axis, whole, 50.0, 2.0).expect("a part");
            axis = ValueAxis::new(Scale::Linear, range, 100.0).expect("it still has two ends");
        }
    }
}
