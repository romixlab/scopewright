//! What was read of a plot as a chart of [ve_chart], and the way back from a mark of it to a row.

use super::edit::AxisName;
use super::read::Scene;
use super::{bars, words};
use eventfull_dataset::{RowIndex, Unit};
use eventfull_dataset_view::{Across, CurveData, CurveSpec, Drawn, PlotData, PlotSpec, Scale, Side, TableData, ValueRange};
use std::sync::Arc;
use ve_chart::{
    Axis, AxisOf, AxisSide, Chart, Column, Dash, Error, Gap, GapWhy, Grow, Hit, Layer, Look, Mark, Pane, Plane, Range, Role, Series, Span,
    Symbol, View, Xy,
};
use ww_si::Index;
use ww_si::units::Item;

/// Of more rows than these a point is a small dot: a cloud.
const CLOUD: usize = 256;
/// The side of a dot of a cloud, in points.
const CLOUD_DOT: f32 = 2.0;
/// How wide a bar at a value of a column is, in points.
const BAR: f32 = 4.0;
/// Of fewer rows across, each has its number.
const EACH_ROW_MAX: f64 = 12.0;
/// How many looks there are: every colour of the theme with every symbol, in every dash.
const LOOKS: u64 = 140;
/// How many curves differ by colour and symbol alone.
const SOLID: u64 = 35;

/// How `curve` of all that are drawn looks, unlike that of the others.
pub(super) fn look(curve: Index<Item, u64>) -> Look {
    let index = curve.get() % LOOKS;
    let dash = [Dash::Solid, Dash::Dashed, Dash::DashDot, Dash::Dotted];
    let dash = dash.get((index / SOLID) as usize).copied().unwrap_or_default();
    Look::series(u8::try_from(index).unwrap_or_default()).dash(dash).unnamed()
}

/// The side of the chart that `axis` is.
pub(super) fn side_of(axis: AxisName) -> AxisSide {
    match axis {
        AxisName::Bottom => AxisSide::Across,
        AxisName::Left => AxisSide::Up,
        AxisName::Right => AxisSide::Right,
    }
}

/// What a chart is made of. While it stays the same, so does the chart but for what its axes show.
#[derive(Clone)]
struct Made {
    data: Arc<PlotData>,
    across: Across,
    curves: Vec<CurveSpec>,
    scales: [Scale; 3],
    /// The name and the look of each curve of each table; `None` where the table does not have the curve.
    names: Vec<Option<(String, Index<Item, u64>)>>,
    bars: Option<bars::Room>,
    has_each_row: bool,
}

impl Made {
    fn of(scene: &Scene) -> Self {
        let spec = &scene.spec;
        let tables = scene.tables.all().count();
        let names = (0..tables).flat_map(|table| (0..spec.curves.len()).map(move |curve| (table, curve)));
        let shown = scene.plot.bottom.values.range;
        let name = |(table, curve): (usize, usize)| {
            let tables = scene.tables.as_ref();
            let look = Index::new(tables.look_of(spec.curves.len(), table, curve));
            tables.draws(table, curve).then(|| (tables.curve_name(spec, table, curve), look))
        };
        Self {
            data: Arc::clone(&scene.data),
            across: spec.across.clone(),
            curves: spec.curves.clone(),
            scales: AxisName::ALL.map(|axis| axis.look(spec).scale),
            names: names.map(name).collect(),
            bars: bars::Room::of(scene),
            has_each_row: spec.across == Across::Rows && shown.hi - shown.lo <= EACH_ROW_MAX,
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.data, &other.data)
            && self.across == other.across
            && self.curves == other.curves
            && self.scales == other.scales
            && self.names == other.names
            && self.bars == other.bars
            && self.has_each_row == other.has_each_row
    }

    /// What is added to the places of the rows: a person counts them from 1.
    fn first(&self) -> f64 {
        if self.across == Across::Rows { 1.0 } else { 0.0 }
    }
}

/// Which curve a layer is of.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Of {
    table: usize,
    curve: usize,
    /// Whether there is an empty place between two rows, as between bars.
    is_apart: bool,
}

/// A row of a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Meant {
    pub(super) table: usize,
    pub(super) curve: usize,
    pub(super) row: RowIndex,
}

/// The chart of a plot.
pub(super) struct PlotChart {
    pub(super) chart: Chart,
    made: Made,
    layers: Vec<Of>,
}

impl PlotChart {
    fn new(made: Made) -> Self {
        let mut layers = Vec::new();
        let mut of = Vec::new();
        for (table, read) in made.data.tables().iter().enumerate().rev() {
            for curve in (0..made.curves.len()).rev() {
                for (layer, is_apart) in curve_layers(&made, (table, read), curve) {
                    layers.push(layer);
                    of.push(Of { table, curve, is_apart });
                }
            }
        }
        let has = |side| made.curves.iter().any(|curve| curve.side == side);
        let left = if has(Side::Left) {
            side_axis(&made, Side::Left)
        } else {
            bare_axis()
        };
        let mut plane = Xy::new(across_axis(&made), left);
        if has(Side::Right) {
            plane = plane.right(side_axis(&made, Side::Right));
        }
        Self { chart: Chart::new([Pane::new(plane, layers)]), made, layers: of }
    }

    /// The chart of `scene`: `before` where it still holds. Its axes reach over what `scene` shows.
    pub(super) fn of(scene: &Scene, before: Option<Self>) -> (Self, Option<Self>) {
        let made = Made::of(scene);
        let (mut now, older) = match before {
            Some(before) if before.made.is_same(&made) => (before, None),
            older => (Self::new(made), older),
        };
        now.reach(scene);
        (now, older)
    }

    /// Lets the axes reach over what `scene` shows.
    fn reach(&mut self, scene: &Scene) {
        let first = self.made.first();
        let plot = &scene.plot;
        let Some(Plane::Xy(plane)) = self.chart.panes.first_mut().map(|pane| &mut pane.plane) else {
            return;
        };
        let give = |axis: &mut Axis, range: ValueRange, by: f64| {
            if let Some(span) = Span::new(range.lo + by, range.hi + by) {
                axis.range = Range::Fixed(span);
            }
        };
        if let AxisOf::Own(axis) = &mut plane.x {
            give(axis, plot.bottom.values.range, first);
        }
        if let AxisOf::Own(axis) = &mut plane.y {
            give(axis, plot.left.values.range, 0.0);
        }
        if let Some((axis, shown)) = plane.right.as_mut().zip(plot.right.as_ref()) {
            give(axis, shown.values.range, 0.0);
        }
    }

    /// The axes there are, each with what is added to its values in the chart.
    fn axes(&self) -> impl Iterator<Item = (AxisName, f64)> {
        let has_right = self.made.curves.iter().any(|curve| curve.side == Side::Right);
        let first = self.made.first();
        let axes = AxisName::ALL.into_iter().filter(move |axis| *axis != AxisName::Right || has_right);
        axes.map(move |axis| (axis, if axis == AxisName::Bottom { first } else { 0.0 }))
    }

    /// `view` with the ranges of `spec` and no others.
    pub(super) fn give_ranges(&self, view: &mut View, spec: &PlotSpec) {
        view.show_whole();
        for (axis, by) in self.axes() {
            let range = axis.look(spec).range;
            view.show(&self.chart, 0, side_of(axis), range.and_then(|range| Span::new(range.lo + by, range.hi + by)));
        }
    }

    /// The ranges that `view` shows.
    pub(super) fn ranges(&self, view: &View) -> Vec<(AxisName, Option<ValueRange>)> {
        let of = |(axis, by): (AxisName, f64)| {
            let part = view.part(&self.chart, 0, side_of(axis));
            (axis, part.map(|part| ValueRange { lo: part.lo() - by, hi: part.hi() - by }))
        };
        self.axes().map(of).collect()
    }

    /// The row that `hit` is.
    pub(super) fn meant(&self, hit: &Hit) -> Option<Meant> {
        let of = self.layers.get(hit.layer)?;
        let place = hit.row? / if of.is_apart { 2 } else { 1 };
        let row = *self.made.data.tables().get(of.table)?.rows().get(place)?;
        Some(Meant { table: of.table, curve: of.curve, row })
    }

    /// `hit` of the chart `older` in this one; without its row where that is not among those read, none where its curve
    /// is not drawn.
    pub(super) fn follow(&self, older: &Self, hit: &Hit) -> Option<Hit> {
        let was = older.layers.get(hit.layer)?;
        let layer = self.layers.iter().position(|of| of == was)?;
        if older.made.across != self.made.across || older.made.curves.get(was.curve) != self.made.curves.get(was.curve) {
            return None;
        }
        let rows = self.made.data.tables().get(was.table)?.rows();
        let row = older.meant(hit).and_then(|meant| rows.binary_search(&meant.row).ok());
        let row = row.map(|row| if was.is_apart { row * 2 } else { row });
        Some(Hit { layer, row, ..*hit })
    }
}

/// The layers of one curve, from the lowest up; whether a layer has empty places between its rows.
fn curve_layers(made: &Made, (table, read): (usize, &TableData), curve: usize) -> Vec<(Layer, bool)> {
    let index = table * made.curves.len() + curve;
    let (Some(spec), Some(values), Some(Some((name, at)))) = (made.curves.get(curve), read.curves().get(curve), made.names.get(index))
    else {
        return Vec::new();
    };
    let look = look(*at);
    let bar = made.bars.filter(|_| spec.drawn == Drawn::Bars).map(|room| room.of_curve(table, curve));
    let shift = made.first() + bar.map_or(0.0, |bar| bar.shift);
    let Some((series, is_line)) = series_of(read, values, shift) else {
        return Vec::new();
    };
    let mut layers = Vec::new();
    let mut add = |mark: Mark, look: Look, is_apart: bool| {
        let layer = Layer::new(name.clone(), mark, look);
        layers.push((if spec.side == Side::Right { layer.right() } else { layer }, is_apart));
    };
    let point = point_look(look, read.rows().len());
    let line = if made.names.iter().flatten().count() > 1 {
        look.marked()
    } else {
        look
    };
    match spec.drawn {
        Drawn::Bars => match made.bars.and_then(|room| room.bins(bar?, read.rows(), values.numbers())) {
            Some(bins) => add(Mark::Bars { bins, grow: Grow::Up }, look, true),
            None => add(Mark::Sticks(series.clone()), look.width(made.bars.map_or(BAR, bars::Room::stick)), false),
        },
        Drawn::Line if is_line => add(Mark::Line(series.clone()), line, false),
        Drawn::LineAndPoints if is_line => {
            add(Mark::Line(series.clone()), look, false);
            add(Mark::Points(series.clone()), point, false);
        }
        Drawn::Line | Drawn::LineAndPoints | Drawn::Points => add(Mark::Points(series.clone()), point, false),
    }
    // a bar would hide an error in its own colour
    let ink = if spec.drawn == Drawn::Bars {
        Look::role(Role::Outline)
    } else {
        look
    };
    if let Some(errors) = errors_of(series, values) {
        add(errors, ink.symbol(Symbol::Dot).size(0.0).unnamed(), false);
    }
    layers
}

/// The look of one point of `rows`: a small dot where they are a cloud.
fn point_look(look: Look, rows: usize) -> Look {
    if rows > CLOUD {
        look.symbol(Symbol::Dot).size(CLOUD_DOT)
    } else {
        look
    }
}

/// The points of `values`, moved by `shift` across, and whether a line can join them: with too many pieces they are a
/// cloud.
fn series_of(read: &TableData, values: &CurveData, shift: f64) -> Option<(Series, bool)> {
    let x: Column = read.across().iter().map(|x| x + shift).collect();
    let y: Column = values.numbers().iter().copied().collect();
    let gaps = read.starts().iter().map(|at| Gap { rows: *at..*at, why: GapWhy::LeftOut }).collect();
    let line = Series::with_gaps(x.clone(), y.clone(), gaps).ok().map(|series| (series, true));
    line.or_else(|| Some((Series::new(x, y).ok()?, false)))
}

/// The error bars of `values` on `series`, where they have some.
fn errors_of(series: Series, values: &CurveData) -> Option<Mark> {
    if values.errors().is_empty() {
        return None;
    }
    let errors: Column = values.errors().iter().map(|error| error.abs()).collect();
    series.measured(Error::Each(errors)).ok().map(Mark::Points)
}

fn unit(unit: &Unit) -> ve_chart::Unit {
    ve_chart::Unit::new(sw_panels::shown_name(unit.symbol()))
}

fn scale(scale: Scale) -> ve_chart::Scale {
    match scale {
        Scale::Linear => ve_chart::Scale::Linear,
        Scale::Log => ve_chart::Scale::Log,
    }
}

fn scale_of(made: &Made, axis: AxisName) -> ve_chart::Scale {
    let at = AxisName::ALL.iter().position(|one| *one == axis);
    scale(at.and_then(|at| made.scales.get(at)).copied().unwrap_or_default())
}

/// The axis of a side, named after its curves.
fn side_axis(made: &Made, side: Side) -> Axis {
    let here = made.curves.iter().filter(|curve| curve.side == side);
    let mut names: Vec<String> = Vec::new();
    for name in here.map(|curve| words::tick(&curve.column)) {
        // curves of several tables may share a column
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let title = names.join(", ");
    let name = if side == Side::Left { AxisName::Left } else { AxisName::Right };
    Axis::new(title, unit(made.data.unit(side))).scale(scale_of(made, name))
}

/// The axis at the left where no curve stands on it.
fn bare_axis() -> Axis {
    Axis::of_names_at("", Vec::<(f64, String)>::new())
}

fn across_axis(made: &Made) -> Axis {
    if made.across != Across::Rows {
        let (name, of) = made.data.across_named();
        return Axis::new(words::tick(name), unit(of)).scale(scale_of(made, AxisName::Bottom));
    }
    let Some(own) = made.data.tables().first() else {
        return Axis::new("Row", "");
    };
    let place = |row: &RowIndex| row.get() as f64 + 1.0;
    if !own.labels().is_empty() {
        let labels = own.rows().iter().zip(own.labels());
        return Axis::of_names_at("Row", labels.filter_map(|(row, label)| Some((place(row), words::tick(label.as_ref()?)))));
    }
    if made.has_each_row {
        return Axis::of_names_at("Row", own.rows().iter().map(|row| (place(row), (row.get().saturating_add(1)).to_string())));
    }
    Axis::new("Row", "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_told_apart_without_colour_and_no_two_of_49_are_alike() {
        let first: Vec<_> = (0..7).map(|index| look(Index::new(index)).symbol).collect();
        assert!(first.iter().enumerate().all(|(at, symbol)| !first.iter().skip(at + 1).any(|other| other == symbol)));
        let palette = ve_chart_ui::palette(&ve_theme::Tokens::dark());
        let looks: Vec<_> = (0..49)
            .map(|index| look(Index::new(index)))
            .map(|look| (palette.role(look.role), look.symbol, look.dash))
            .collect();
        assert!(looks.iter().enumerate().all(|(at, look)| !looks.iter().skip(at + 1).any(|other| other == look)));
    }
}
