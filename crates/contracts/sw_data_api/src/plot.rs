//! A plot described by values: it is part of a layout and of `data.plot`, never of a widget alone.

use crate::table::ColumnName;
#[cfg(feature = "std")]
use crate::table::ColumnNameOwned;
use sw_api_types::DataRef;
#[cfg(feature = "std")]
use sw_api_types::DataRefOwned;
use ww_api::prelude::*;

/// Most curves of a plot.
// spirit-level: allow(exact-units-plain-number) a MaxLen bound, which wire_weaver takes as a plain usize
pub const CURVES_MAX: usize = 32;
/// Most tables drawn under a plot's own.
pub const OVERLAYS_MAX: usize = 32;

/// What lies across a plot.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum PlotAcross<'i> {
    /// The rows in their order, named by the first label column: results per board. It is no time.
    Rows,
    /// The numbers of this column.
    Column(ColumnName<'i>),
}

/// The axis a curve stands on.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum PlotSide {
    /// At the left.
    Left,
    /// At the right, for another unit.
    Right,
}

/// How the points of a curve are drawn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum CurveLook {
    /// A line, broken where a cell is missing.
    Line,
    /// A dot each.
    Points,
    /// A line with a dot at each row.
    LineAndPoints,
    /// A bar each.
    Bars,
}

/// One curve.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PlotCurve<'i> {
    /// Its column of numbers.
    pub column: ColumnName<'i>,
    /// The axis it stands on. The first curve on a side gives that axis its unit.
    pub side: PlotSide,
    /// How it is drawn.
    pub look: CurveLook,
}

/// How values are placed along an axis.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum PlotScale {
    /// The same distance for the same difference.
    Linear,
    /// The same distance for the same ratio; its range begins above 0.
    Log,
}

/// Where an axis begins and ends, in its unit.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PlotRange {
    /// Where it begins.
    pub from: f64,
    /// Where it ends, above `from`.
    pub to: f64,
}

/// One axis.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq))]
pub struct PlotAxis {
    /// How values are placed along it.
    pub scale: PlotScale,
    /// Its ends; `None` fits what is drawn.
    pub range: Option<PlotRange>,
}

/// What a plot shows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Plot<'i> {
    /// What lies across.
    pub across: PlotAcross<'i>,
    /// The curves, the first in front; at least one.
    pub curves: MaxLen<RefVec<'i, PlotCurve<'i>>, CURVES_MAX>,
    /// The axis across.
    pub bottom: PlotAxis,
    /// The axis at the left.
    pub left: PlotAxis,
    /// The axis at the right, drawn where a curve stands on it.
    pub right: PlotAxis,
    /// Other tables with the same columns drawn under this one: a family, an older run.
    pub overlay: MaxLen<RefVec<'i, DataRef<'i>>, OVERLAYS_MAX>,
}
