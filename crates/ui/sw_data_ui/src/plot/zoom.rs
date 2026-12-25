//! The ranges a zoom, a pan and a pull at an axis make.

use eventfull_dataset_view::{Scale, ValueAxis, ValueRange};

/// The narrowest range, as a share of its greatest end: below it neighbouring numbers of an `f64` stand apart.
const NARROWEST: f64 = 1e-12;

/// The range from `lo` to `hi`, where an axis of `scale` can have it: two ends that are numbers and stand apart, above 0
/// on a log axis.
fn range(scale: Scale, lo: f64, hi: f64) -> Option<ValueRange> {
    let is_wide = hi - lo > lo.abs().max(hi.abs()) * NARROWEST;
    let is_placed = scale == Scale::Linear || lo > 0.0;
    ((hi - lo).is_finite() && is_wide && is_placed).then_some(ValueRange { lo, hi })
}

/// `axis` with `share` of what it shows, the value `about` points from its low end left where it is: 0.5 zooms in to
/// half. `None` where there is no such range.
pub(super) fn scaled(axis: &ValueAxis, about: f64, share: f64) -> Option<ValueRange> {
    let end = |px: f64| axis.value(about + (px - about) * share);
    range(axis.scale, end(0.0), end(axis.len_px))
}

/// `axis` moved so that what was `by` points from its low end is at that end.
pub(super) fn moved(axis: &ValueAxis, by: f64) -> Option<ValueRange> {
    range(axis.scale, axis.value(by), axis.value(axis.len_px + by))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(scale: Scale, lo: f64, hi: f64) -> ValueAxis {
        ValueAxis::new(scale, ValueRange { lo, hi }, 100.0).expect("a range")
    }

    fn close(range: Option<ValueRange>, lo: f64, hi: f64) {
        let range = range.expect("a range");
        let is_close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs().max(1.0);
        assert!(is_close(range.lo, lo), "{range:?} begins at {lo}");
        assert!(is_close(range.hi, hi), "{range:?} ends at {hi}");
    }

    #[test]
    fn the_value_under_the_pointer_stays() {
        close(scaled(&axis(Scale::Linear, 0.0, 10.0), 20.0, 0.5), 1.0, 6.0);
        close(scaled(&axis(Scale::Log, 1.0, 1e4), 50.0, 0.5), 10.0, 1e3);
    }

    #[test]
    fn a_pan_keeps_the_span_and_a_log_axis_its_ratio() {
        close(moved(&axis(Scale::Linear, 0.0, 10.0), 25.0), 2.5, 12.5);
        close(moved(&axis(Scale::Log, 1.0, 1e4), 25.0), 10.0, 1e5);
    }

    #[test]
    fn a_range_no_axis_can_have_is_none() {
        assert_eq!(scaled(&axis(Scale::Linear, 1.0, 1.000_000_000_01), 50.0, 1e-3), None);
        assert_eq!(scaled(&axis(Scale::Linear, -1e300, 1e300), 50.0, 1e20), None);
        assert_eq!(scaled(&axis(Scale::Log, 1e-300, 1e300), 50.0, 1e20), None);
        assert_eq!(moved(&axis(Scale::Linear, 0.0, 1.0), f64::NAN), None);
    }
}
