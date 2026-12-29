//! A plot as a layout keeps it: a JSON document with its columns, its axes, the curves of other tables and the lifts.

use crate::curves::{ADDED_MAX, Added, Curves, Lift, Which};
use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotSpec, Scale, Side, ValueRange};
use serde::{Deserialize, Serialize};
use std::fmt;

/// The longest document of a plot that is read, in bytes.
pub const KEPT_BYTES_MAX: usize = 256 * 1024;
/// The version of the document. A later one is refused and kept as it is.
const VERSION: u32 = 1;

/// Why a text is no plot that this version shows.
#[derive(Debug)]
pub enum NotAPlot {
    /// It is longer than [KEPT_BYTES_MAX].
    TooLong,
    /// It is no JSON document of a plot.
    Json(serde_json::Error),
    /// A later version wrote it.
    Later,
    /// A value in it can't be, and why.
    Value(&'static str),
}

impl fmt::Display for NotAPlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "it is longer than {} KiB", KEPT_BYTES_MAX / 1024),
            Self::Json(error) => write!(f, "it is no document of a plot: {error}"),
            Self::Later => f.write_str("a later version of the app wrote it"),
            Self::Value(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for NotAPlot {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::TooLong | Self::Later | Self::Value(_) => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    /// The version.
    plot: u32,
    /// None for the rows.
    #[serde(default)]
    across: Option<String>,
    curves: Vec<KeptCurve>,
    #[serde(default)]
    bottom: KeptAxis,
    #[serde(default)]
    left: KeptAxis,
    #[serde(default)]
    right: KeptAxis,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct KeptAxis {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    log: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    range: Option<(f64, f64)>,
}

/// A curve; one of another table names it.
#[derive(Serialize, Deserialize)]
struct KeptCurve {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table: Option<String>,
    column: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    across: Option<String>,
    side: KeptSide,
    look: KeptLook,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    hidden: bool,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    factor: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    shift: f64,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KeptSide {
    Left,
    Right,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum KeptLook {
    Line,
    Points,
    LineAndPoints,
    Bars,
}

fn one() -> f64 {
    1.0
}

fn is_one(value: &f64) -> bool {
    *value == 1.0
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl KeptCurve {
    fn of(spec: CurveSpec, lift: Lift) -> Self {
        Self {
            table: None,
            column: spec.column,
            across: None,
            side: match spec.side {
                Side::Left => KeptSide::Left,
                Side::Right => KeptSide::Right,
            },
            look: match spec.drawn {
                Drawn::Line => KeptLook::Line,
                Drawn::Points => KeptLook::Points,
                Drawn::LineAndPoints => KeptLook::LineAndPoints,
                Drawn::Bars => KeptLook::Bars,
            },
            hidden: false,
            factor: lift.factor(),
            shift: lift.shift(),
        }
    }

    fn of_added(added: &Added) -> Self {
        let spec = CurveSpec {
            column: added.column.clone(),
            side: added.side,
            drawn: added.drawn,
        };
        Self {
            table: Some(added.table.clone()),
            across: added.across.clone(),
            hidden: added.is_hidden,
            ..Self::of(spec, added.lift)
        }
    }

    fn side(&self) -> Side {
        match self.side {
            KeptSide::Left => Side::Left,
            KeptSide::Right => Side::Right,
        }
    }

    fn drawn(&self) -> Drawn {
        match self.look {
            KeptLook::Line => Drawn::Line,
            KeptLook::Points => Drawn::Points,
            KeptLook::LineAndPoints => Drawn::LineAndPoints,
            KeptLook::Bars => Drawn::Bars,
        }
    }
}

impl From<AxisLook> for KeptAxis {
    fn from(look: AxisLook) -> Self {
        Self {
            log: look.scale == Scale::Log,
            range: look.range.map(|range| (range.lo, range.hi)),
        }
    }
}

impl From<KeptAxis> for AxisLook {
    fn from(kept: KeptAxis) -> Self {
        Self {
            scale: if kept.log { Scale::Log } else { Scale::Linear },
            // one that an axis cannot show fits what is drawn instead
            range: kept
                .range
                .filter(|(lo, hi)| lo < hi && (!kept.log || *lo > 0.0))
                .map(|(lo, hi)| ValueRange { lo, hi }),
        }
    }
}

/// The document of the plot `spec` with `curves`.
///
/// # Errors
///
/// Where it can't be written as JSON.
pub fn to_keep(spec: &PlotSpec, curves: &Curves) -> Result<String, serde_json::Error> {
    let own = spec
        .curves
        .iter()
        .map(|curve| KeptCurve::of(curve.clone(), curves.lift(&Which::Own(curve.column.clone()))));
    let kept = Kept {
        plot: VERSION,
        across: match &spec.across {
            Across::Rows => None,
            Across::Column(name) => Some(name.clone()),
        },
        curves: own.chain(curves.added().iter().map(KeptCurve::of_added)).collect(),
        bottom: spec.bottom.into(),
        left: spec.left.into(),
        right: spec.right.into(),
    };
    serde_json::to_string(&kept)
}

/// The plot that [to_keep] wrote. Whether the tables and their columns are still there is not looked at.
///
/// # Errors
///
/// Where it is no such document, or one of a later version.
pub fn from_kept(json: &str) -> Result<(PlotSpec, Curves), NotAPlot> {
    #[derive(Deserialize)]
    struct Version {
        plot: u32,
    }
    if json.len() > KEPT_BYTES_MAX {
        return Err(NotAPlot::TooLong);
    }
    // a later version may have other fields: it is told by its number first
    let version: Version = serde_json::from_str(json).map_err(NotAPlot::Json)?;
    if version.plot > VERSION {
        return Err(NotAPlot::Later);
    }
    let kept: Kept = serde_json::from_str(json).map_err(NotAPlot::Json)?;
    let mut spec = PlotSpec {
        across: kept.across.map_or(Across::Rows, Across::Column),
        curves: Vec::new(),
        bottom: kept.bottom.into(),
        left: kept.left.into(),
        right: kept.right.into(),
        overlay: Vec::new(),
    };
    let mut curves = Curves::default();
    for curve in kept.curves {
        let lift = Lift::new(curve.factor, curve.shift).ok_or(NotAPlot::Value("the scale of a curve is above 0"))?;
        let (side, drawn) = (curve.side(), curve.drawn());
        let Some(table) = curve.table else {
            curves.set_lift(&Which::Own(curve.column.clone()), lift);
            spec.curves.push(CurveSpec { column: curve.column, side, drawn });
            continue;
        };
        if curves.added().len() == ADDED_MAX {
            return Err(NotAPlot::Value("it has more curves of other tables than a plot can have"));
        }
        curves.add(Added {
            table,
            column: curve.column,
            across: curve.across,
            side,
            drawn,
            is_hidden: curve.hidden,
            lift,
        });
    }
    Ok((spec, curves))
}
