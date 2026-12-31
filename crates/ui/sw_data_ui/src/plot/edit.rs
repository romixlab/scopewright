//! What a person changes of a plot.

use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotSpec, Scale, Side, ValueRange};
use sw_plot_curves::Edit;

/// The most curves of a plot, as many as a kept one has room for.
pub(super) const CURVES_MAX: usize = sw_api::sw_data_api::CURVES_MAX;

/// One of the three axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AxisName {
    Bottom,
    Left,
    Right,
}

impl AxisName {
    /// The axes, in the order their buttons stand.
    pub(super) const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Bottom];

    /// The side curves stand on it, if they do.
    pub(super) fn side(self) -> Option<Side> {
        match self {
            Self::Bottom => None,
            Self::Left => Some(Side::Left),
            Self::Right => Some(Side::Right),
        }
    }

    /// What it is called.
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Bottom => "Bottom axis",
            Self::Left => "Left axis",
            Self::Right => "Right axis",
        }
    }

    pub(super) fn look(self, spec: &PlotSpec) -> AxisLook {
        match self {
            Self::Bottom => spec.bottom,
            Self::Left => spec.left,
            Self::Right => spec.right,
        }
    }

    fn look_mut(self, spec: &mut PlotSpec) -> &mut AxisLook {
        match self {
            Self::Bottom => &mut spec.bottom,
            Self::Left => &mut spec.left,
            Self::Right => &mut spec.right,
        }
    }
}

/// The axis at `side`.
fn at_side(side: Side) -> AxisName {
    match side {
        Side::Left => AxisName::Left,
        Side::Right => AxisName::Right,
    }
}

/// The other side.
pub(super) fn other(side: Side) -> Side {
    match side {
        Side::Left => Side::Right,
        Side::Right => Side::Left,
    }
}

/// One change of a plot; a curve is named by its place in [PlotSpec::curves].
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Change {
    /// What lies across.
    Across(Across),
    /// The column stands on the side: a new curve, or the one there is, moved.
    Stand(String, Side),
    /// The curve goes to the side.
    Move(usize, Side),
    /// The curve is drawn so.
    Look(usize, Drawn),
    /// The curve leaves; the last one stays.
    Remove(usize),
    /// The axis has this scale.
    Scale(AxisName, Scale),
    /// The axis shows this range; `None` fits what is drawn.
    Range(AxisName, Option<ValueRange>),
    /// Every axis fits what is drawn.
    FitAll,
    /// What is beside the spec changes: [Beside::apply](super::beside::Beside::apply) does it.
    Beside(Edit),
    /// A menu of the tables of the project is open; the plot stays as it is.
    Listing,
    /// The table at the place of a family was ticked, or its tick taken off: whoever shows the family changes the plot.
    Tick(usize),
}

/// Makes `change` in `spec`. A curve that is not there changes nothing.
///
/// An axis whose curves change fits them again: another first curve may give it another unit.
pub(super) fn apply(spec: &mut PlotSpec, change: Change) {
    match change {
        Change::Across(across) => lay_across(spec, across),
        Change::Stand(column, side) => stand(spec, column, side),
        Change::Move(at, side) => go(spec, at, side),
        Change::Look(at, drawn) => {
            if let Some(curve) = spec.curves.get_mut(at) {
                curve.drawn = drawn;
            }
        }
        Change::Remove(at) => remove(spec, at),
        Change::Scale(axis, scale) => rescale(axis.look_mut(spec), scale),
        Change::Range(axis, range) => axis.look_mut(spec).range = range,
        Change::FitAll => fit_all(spec),
        Change::Beside(_) | Change::Listing | Change::Tick(_) => {}
    }
    sane(spec);
}

/// Gives an axis the `scale`. A range that reaches 0 or below does not go on a log axis: it fits again.
fn rescale(look: &mut AxisLook, scale: Scale) {
    look.scale = scale;
    look.range = look.range.filter(|range| scale == Scale::Linear || range.lo > 0.0);
}

/// Makes `spec` one a plot can show: the rows in their order have no log axis.
pub(super) fn sane(spec: &mut PlotSpec) {
    if spec.across == Across::Rows {
        spec.bottom.scale = Scale::Linear;
    }
}

/// Every axis fits what is drawn.
pub(super) fn fit_all(spec: &mut PlotSpec) {
    for axis in AxisName::ALL {
        axis.look_mut(spec).range = None;
    }
}

fn lay_across(spec: &mut PlotSpec, across: Across) {
    if spec.across != across {
        spec.across = across;
        spec.bottom = AxisLook::default();
    }
}

/// `column` stands on `side`: moved where it is drawn already, else as a new curve while there is room for one.
fn stand(spec: &mut PlotSpec, column: String, side: Side) {
    if let Some(at) = spec.curves.iter().position(|curve| curve.column == column) {
        go(spec, at, side);
    } else if spec.curves.len() < CURVES_MAX {
        let drawn = spec.curves.first().map(|curve| curve.drawn).unwrap_or_default();
        changed(spec, side);
        spec.curves.push(CurveSpec { column, side, drawn });
    }
}

/// The curve `at` leaves, unless it is the last one.
fn remove(spec: &mut PlotSpec, at: usize) {
    if spec.curves.len() > 1 && at < spec.curves.len() {
        let side = spec.curves.remove(at).side;
        changed(spec, side);
    }
}

/// The curve `at` goes to `side`.
fn go(spec: &mut PlotSpec, at: usize, side: Side) {
    let Some(from) = spec.curves.get(at).map(|curve| curve.side).filter(|from| *from != side) else {
        return;
    };
    changed(spec, side);
    if let Some(curve) = spec.curves.get_mut(at) {
        curve.side = side;
    }
    changed(spec, from);
}

/// The axis at `side` gets or lost a curve: it fits again, and one without a curve starts anew.
fn changed(spec: &mut PlotSpec, side: Side) {
    let is_empty = spec.curves.iter().all(|curve| curve.side != side);
    let look = at_side(side).look_mut(spec);
    *look = AxisLook {
        scale: if is_empty { Scale::default() } else { look.scale },
        range: None,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const RANGE: Option<ValueRange> = Some(ValueRange { lo: -1.0, hi: 1.0 });

    fn spec() -> PlotSpec {
        let curve = |column: &str, side| CurveSpec { column: column.to_owned(), side, drawn: Drawn::Points };
        PlotSpec {
            across: Across::Column("frequency".to_owned()),
            curves: vec![curve("gain", Side::Left), curve("phase", Side::Right)],
            bottom: AxisLook { scale: Scale::Log, range: None },
            left: AxisLook { scale: Scale::Linear, range: RANGE },
            right: AxisLook { scale: Scale::Log, range: None },
            overlay: Vec::new(),
        }
    }

    fn after(change: Change) -> PlotSpec {
        let mut spec = spec();
        apply(&mut spec, change);
        spec
    }

    fn standing(spec: &PlotSpec) -> Vec<(&str, Side)> {
        spec.curves.iter().map(|curve| (curve.column.as_str(), curve.side)).collect()
    }

    #[test]
    fn a_column_is_added_as_the_others_look_or_moved() {
        let added = after(Change::Stand("ripple".to_owned(), Side::Left));
        assert_eq!(standing(&added), [("gain", Side::Left), ("phase", Side::Right), ("ripple", Side::Left)]);
        assert_eq!(added.curves.last().map(|curve| curve.drawn), Some(Drawn::Points));
        assert_eq!(added.left.range, None, "the new curve is in sight");
        let moved = after(Change::Stand("phase".to_owned(), Side::Left));
        assert_eq!(standing(&moved), [("gain", Side::Left), ("phase", Side::Left)]);
        assert_eq!(moved.right, AxisLook::default(), "an axis without a curve starts anew");
        assert_eq!(after(Change::Stand("gain".to_owned(), Side::Left)), spec(), "it stands there already");
    }

    #[test]
    fn a_curve_leaves_but_not_the_last_one() {
        let mut one = after(Change::Remove(0));
        assert_eq!(standing(&one), [("phase", Side::Right)]);
        apply(&mut one, Change::Remove(0));
        assert_eq!(standing(&one), [("phase", Side::Right)]);
        assert_eq!(after(Change::Remove(7)), spec());
    }

    #[test]
    fn no_more_curves_than_a_kept_plot_has() {
        let mut spec = spec();
        for number in 0..CURVES_MAX * 2 {
            apply(&mut spec, Change::Stand(number.to_string(), Side::Left));
        }
        assert_eq!(spec.curves.len(), CURVES_MAX);
    }

    #[test]
    fn a_log_axis_drops_a_range_it_can_not_have() {
        let log = after(Change::Scale(AxisName::Left, Scale::Log));
        assert_eq!(log.left, AxisLook { scale: Scale::Log, range: None });
        assert_eq!(after(Change::Scale(AxisName::Left, Scale::Linear)).left.range, RANGE);
    }

    #[test]
    fn rows_across_have_no_log_axis() {
        let rows = after(Change::Across(Across::Rows));
        assert_eq!(rows.bottom, AxisLook::default());
        let mut log = rows;
        apply(&mut log, Change::Scale(AxisName::Bottom, Scale::Log));
        assert_eq!(log.bottom.scale, Scale::Linear);
    }

    #[test]
    fn fit_all_keeps_the_scales() {
        let fits = after(Change::FitAll);
        assert_eq!([fits.bottom.range, fits.left.range, fits.right.range], [None; 3]);
        assert_eq!(fits.bottom.scale, Scale::Log);
    }
}
