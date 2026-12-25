//! A plot's spec as a layout and `data.plot` keep it, and back.

use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotSpec, Scale, Side, ValueRange};
use sw_api::sw_api_types::DataRefOwned;
use sw_api::sw_data_api::{
    CURVES_MAX, ColumnNameOwned, CurveLook, OVERLAYS_MAX, PlotAcrossOwned, PlotAxis, PlotCurveOwned, PlotOwned, PlotRange, PlotScale,
    PlotSide,
};
use ww_api::prelude::MaxLen;

/// What a value of a later version is called in a refusal.
const LATER: &str = "The plot was saved by a later version, which this one can't show.";

/// The spec a kept plot describes, and the tables drawn under it, which [PlotView::set_overlays](crate::PlotView)
/// takes once they are open; [PlotSpec::overlay] stays empty.
///
/// It says nothing of a table: whether the columns are there is checked when it is shown. The error is a sentence for
/// the person.
pub fn plot_from_kept(kept: PlotOwned) -> Result<(PlotSpec, Vec<DataRefOwned>), String> {
    let across = match kept.across {
        PlotAcrossOwned::Rows => Across::Rows,
        PlotAcrossOwned::Column(name) => Across::Column(name.0.into_inner()),
        PlotAcrossOwned::Unknown(_) => return Err(LATER.to_owned()),
    };
    let curves = kept.curves.into_inner().into_iter().map(curve_from_kept);
    let spec = PlotSpec {
        across,
        curves: curves.collect::<Result<_, _>>()?,
        bottom: axis_from_kept(kept.bottom)?,
        left: axis_from_kept(kept.left)?,
        right: axis_from_kept(kept.right)?,
        overlay: Vec::new(),
    };
    Ok((spec, kept.overlay.into_inner()))
}

/// `spec` as a layout keeps it, over the tables at `overlay`. [PlotSpec::overlay] is not looked at: it has names for the
/// legend, no places.
///
/// The error is a sentence for the person: more curves or tables than a kept plot has room for, or a longer name.
pub fn plot_to_keep(spec: &PlotSpec, overlay: Vec<DataRefOwned>) -> Result<PlotOwned, String> {
    let across = match &spec.across {
        Across::Rows => PlotAcrossOwned::Rows,
        Across::Column(name) => PlotAcrossOwned::Column(name_to_keep(name)?),
    };
    let curves = spec.curves.iter().map(|curve| {
        Ok(PlotCurveOwned {
            column: name_to_keep(&curve.column)?,
            side: match curve.side {
                Side::Left => PlotSide::Left,
                Side::Right => PlotSide::Right,
            },
            look: match curve.drawn {
                Drawn::Line => CurveLook::Line,
                Drawn::Points => CurveLook::Points,
                Drawn::LineAndPoints => CurveLook::LineAndPoints,
                Drawn::Bars => CurveLook::Bars,
            },
        })
    });
    let curves = curves.collect::<Result<Vec<_>, String>>()?;
    let curves = MaxLen::new(curves).ok();
    let overlay = MaxLen::new(overlay).ok();
    Ok(PlotOwned {
        across,
        curves: curves.ok_or_else(|| format!("The plot has too many curves to keep: {CURVES_MAX} at most."))?,
        bottom: axis_to_keep(spec.bottom),
        left: axis_to_keep(spec.left),
        right: axis_to_keep(spec.right),
        overlay: overlay.ok_or_else(|| format!("The plot has too many tables to keep: {OVERLAYS_MAX} at most."))?,
    })
}

fn name_to_keep(name: &str) -> Result<ColumnNameOwned, String> {
    let kept = MaxLen::new(name.to_owned()).ok().map(ColumnNameOwned);
    kept.ok_or_else(|| format!("The name of the column {} is too long to keep.", sw_panels::shown_name(name)))
}

fn curve_from_kept(kept: PlotCurveOwned) -> Result<CurveSpec, String> {
    Ok(CurveSpec {
        column: kept.column.0.into_inner(),
        side: match kept.side {
            PlotSide::Left => Side::Left,
            PlotSide::Right => Side::Right,
            PlotSide::Unknown(_) => return Err(LATER.to_owned()),
        },
        drawn: match kept.look {
            CurveLook::Line => Drawn::Line,
            CurveLook::Points => Drawn::Points,
            CurveLook::LineAndPoints => Drawn::LineAndPoints,
            CurveLook::Bars => Drawn::Bars,
            CurveLook::Unknown(_) => return Err(LATER.to_owned()),
        },
    })
}

fn axis_from_kept(kept: PlotAxis) -> Result<AxisLook, String> {
    let scale = match kept.scale {
        PlotScale::Linear => Scale::Linear,
        PlotScale::Log => Scale::Log,
        PlotScale::Unknown(_) => return Err(LATER.to_owned()),
    };
    Ok(AxisLook {
        scale,
        range: kept.range.map(|range| ValueRange { lo: range.from, hi: range.to }),
    })
}

fn axis_to_keep(look: AxisLook) -> PlotAxis {
    PlotAxis {
        scale: match look.scale {
            Scale::Linear => PlotScale::Linear,
            Scale::Log => PlotScale::Log,
        },
        range: look.range.map(|range| PlotRange { from: range.lo, to: range.hi }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned};

    fn at(path: &str) -> DataRefOwned {
        let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
        DataRefOwned { place: DataPlaceOwned::Project, path }
    }

    fn curve(column: &str, side: Side, drawn: Drawn) -> CurveSpec {
        CurveSpec { column: column.to_owned(), side, drawn }
    }

    #[test]
    fn a_plot_kept_and_read_back_is_the_same() {
        let spec = PlotSpec {
            across: Across::Column("frequency".to_owned()),
            curves: vec![
                curve("gain", Side::Left, Drawn::Line),
                curve("phase", Side::Right, Drawn::Points),
                curve("group delay", Side::Right, Drawn::LineAndPoints),
                curve("ripple", Side::Left, Drawn::Bars),
            ],
            bottom: AxisLook {
                scale: Scale::Log,
                range: Some(ValueRange { lo: 100.0, hi: 1e6 }),
            },
            left: AxisLook { scale: Scale::Linear, range: None },
            right: AxisLook {
                scale: Scale::Linear,
                range: Some(ValueRange { lo: -180.0, hi: 0.0 }),
            },
            overlay: Vec::new(),
        };
        let kept = plot_to_keep(&spec, vec![at("data/hot"), at("data/cold")]).expect("it fits");
        let (back, overlay) = plot_from_kept(kept).expect("it is of this version");
        assert_eq!(back, spec);
        assert_eq!(overlay, [at("data/hot"), at("data/cold")]);
    }

    #[test]
    fn a_plot_along_the_rows_is_kept_too() {
        let spec = PlotSpec {
            curves: vec![curve("ripple", Side::Left, Drawn::Bars)],
            ..PlotSpec::default()
        };
        let kept = plot_to_keep(&spec, Vec::new()).expect("it fits");
        assert_eq!(plot_from_kept(kept).expect("it is of this version"), (spec, Vec::new()));
    }

    #[test]
    fn names_for_the_legend_are_not_kept_as_places() {
        let curves = vec![curve("ripple", Side::Left, Drawn::Bars)];
        let spec = PlotSpec {
            curves, overlay: vec!["85 °C".to_owned()], ..PlotSpec::default()
        };
        let kept = plot_to_keep(&spec, Vec::new()).expect("it fits");
        assert!(kept.overlay.is_empty());
    }

    #[test]
    fn what_does_not_fit_a_kept_plot_is_refused_in_words() {
        let many = PlotSpec {
            curves: vec![curve("gain", Side::Left, Drawn::Line); 33],
            ..PlotSpec::default()
        };
        let refused = plot_to_keep(&many, Vec::new()).expect_err("33 curves");
        assert!(refused.contains("too many curves"), "{refused}");
        let long = PlotSpec { across: Across::Column("x".repeat(300)), ..PlotSpec::default() };
        let refused = plot_to_keep(&long, Vec::new()).expect_err("a name of 300 bytes");
        assert!(refused.contains("too long"), "{refused}");
    }

    #[test]
    fn a_plot_of_a_later_version_is_refused_in_words() {
        let spec = PlotSpec {
            curves: vec![curve("gain", Side::Left, Drawn::Line)],
            ..PlotSpec::default()
        };
        let mut kept = plot_to_keep(&spec, Vec::new()).expect("it fits");
        kept.left.scale = PlotScale::Unknown(9);
        assert_eq!(plot_from_kept(kept), Err(LATER.to_owned()));
    }
}
