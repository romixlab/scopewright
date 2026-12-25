//! Limits as lines in a plot, as marks beside rows and in words (DATA-10).

use crate::open::OpenTable;
use crate::reading::{Reader, Reading};
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use eventfull_dataset::{Columns, RowCount, RowIndex, RowSet, TableSource, Unit};
use eventfull_dataset_view::{ColumnLimit, Limits, Mask, Outside, Plot, PlotAxis, ValueAxis, ViewError};
use std::fmt::Display;
use ve_theme::Tokens;

/// The most limits, and the most masks, that are drawn and that say why a row is outside. A table may carry any number;
/// the count of rows outside takes all of them.
const LIMITS_MAX: usize = 64;
/// The most points of a mask's line that are drawn.
const MASK_POINTS_MAX: usize = 4096;
/// The most characters of an error that is shown.
const ERROR_CHARS_MAX: usize = 200;
/// The dash and the gap of a lower line, in points; an upper one is solid.
const DASH: (f32, f32) = (6.0, 4.0);
/// How long the arrow of a limit outside the range is, in points.
const ARROW: f32 = 10.0;
/// The room between a line, an edge or an arrow and its label, in points.
const GAP: f32 = 3.0;

/// Which end of a range a limit is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Lower,
    Upper,
}

impl End {
    fn short(self) -> &'static str {
        match self {
            Self::Lower => "min",
            Self::Upper => "max",
        }
    }

    fn outside(self) -> &'static str {
        match self {
            Self::Lower => "below",
            Self::Upper => "above",
        }
    }
}

/// Where a line's numbers stand: the axis, and which edge of the area its labels keep to.
#[derive(Clone, Copy)]
enum Stands<'a> {
    Left(&'a PlotAxis),
    Right(&'a PlotAxis),
    Across(&'a PlotAxis),
}

/// Draws the limits and masks of `limits` that `plot` shows, over the plot's `area` on the screen.
///
/// A limit of a column is a line on its axis, a mask its edges over the columns drawn. What is off the axes is not
/// drawn. The plot view calls it after its curves, each frame, with the columns of its table.
///
/// An upper limit is a solid line, a lower one dashed, each labelled `max 6 dB` or `min 4 dB`; the column's name comes
/// first where its axis holds several. A limit beyond the range shown is an arrow at that edge with the same label; one
/// at or below 0 has no place on a log axis. A mask is drawn only over its own across column.
///
/// A limit is in the unit of its column in `columns`, which its label writes, and is converted into the unit of its
/// axis. One of a column that is not in `columns`, or whose unit does not go with the axis', is not drawn.
pub fn lines(painter: &Painter, area: Rect, plot: &Plot, columns: &Columns, limits: &Limits) {
    let ctx = painter.ctx();
    let tokens = Tokens::of(ctx, ctx.theme());
    let painter = painter.with_clip_rect(area);
    let draw = Draw { painter, area, columns, ink: tokens.colors.warn, tokens: &tokens };
    for limit in limits.columns.iter().take(LIMITS_MAX) {
        draw.column(plot, limit);
    }
    for mask in limits.masks.iter().take(LIMITS_MAX) {
        draw.mask(plot, mask);
    }
}

/// The names an axis' title holds: `gain, phase (°)` holds `gain` and `phase`.
fn names(axis: &PlotAxis) -> &str {
    let unit = format!(" ({})", axis.unit);
    match axis.title.strip_suffix(&unit) {
        Some(names) if !axis.unit.is_none() => names,
        _ => &axis.title,
    }
}

/// Whether `column` stands on `axis`.
fn holds(axis: &PlotAxis, column: &str) -> bool {
    let names = names(axis);
    names == column || names.split(", ").any(|name| name == column)
}

/// `value` with its unit: `6 dB`, `2.5e-7 A`.
fn amount(value: f64, unit: &impl Display) -> String {
    let size = value.abs();
    let number = if size != 0.0 && !(1e-4..1e9).contains(&size) {
        format!("{value:e}")
    } else {
        value.to_string()
    };
    let unit = sw_panels::shown_name(&unit.to_string());
    if unit.is_empty() { number } else { format!("{number} {unit}") }
}

/// What draws the lines of one plot.
struct Draw<'a> {
    painter: Painter,
    area: Rect,
    columns: &'a Columns,
    ink: Color32,
    tokens: &'a Tokens,
}

impl Draw<'_> {
    fn stroke(&self) -> Stroke {
        Stroke::new(self.tokens.stroke.thin, self.ink)
    }

    /// The unit of the column named `name`, and the factor from it into the unit of `axis`; `None` where they do not go
    /// together.
    fn unit(&self, name: &str, axis: &PlotAxis) -> Option<(&Unit, f64)> {
        let column = self.columns.find(name).and_then(|at| self.columns.get(at)).ok()?;
        Some((&column.unit, column.unit.factor_to(&axis.unit)?))
    }

    fn column(&self, plot: &Plot, limit: &ColumnLimit) {
        let mut stands = Vec::new();
        if holds(&plot.left, limit.column()) {
            stands.push(Stands::Left(&plot.left));
        }
        if let Some(right) = plot.right.as_ref().filter(|right| holds(right, limit.column())) {
            stands.push(Stands::Right(right));
        }
        // where the rows lie across, the bottom axis has no title and holds no column
        if !plot.bottom.title.is_empty() && holds(&plot.bottom, limit.column()) {
            stands.push(Stands::Across(&plot.bottom));
        }
        for stand in stands {
            for (end, value) in [(End::Lower, limit.lower()), (End::Upper, limit.upper())] {
                if let Some(value) = value {
                    self.limit(stand, limit.column(), (end, value));
                }
            }
        }
    }

    fn limit(&self, stand: Stands<'_>, column: &str, (end, value): (End, f64)) {
        let (Stands::Left(axis) | Stands::Right(axis) | Stands::Across(axis)) = stand;
        let Some((unit, factor)) = self.unit(column, axis) else {
            return;
        };
        let Some(along) = axis.values.px(value * factor) else {
            return;
        };
        let several = names(axis) != column;
        let name = if several {
            format!("{} ", sw_panels::shown_name(column))
        } else {
            String::new()
        };
        let label = format!("{name}{} {}", end.short(), amount(value, unit));
        if along < 0.0 || along > axis.values.len_px {
            self.arrow(stand, (end, along < 0.0), &label);
            return;
        }
        let area = self.area;
        #[expect(clippy::cast_possible_truncation, reason = "a place inside the plot")]
        let along = along as f32;
        let (ends, at, align) = match stand {
            Stands::Across(_) => {
                let x = area.left() + along;
                let (at, align) = match end {
                    End::Lower => (pos2(x - GAP, area.top() + GAP), Align2::RIGHT_TOP),
                    End::Upper => (pos2(x + GAP, area.top() + GAP), Align2::LEFT_TOP),
                };
                ([pos2(x, area.top()), pos2(x, area.bottom())], at, align)
            }
            Stands::Left(_) | Stands::Right(_) => {
                let y = area.bottom() - along;
                let left = matches!(stand, Stands::Left(_));
                let x = if left { area.left() + GAP } else { area.right() - GAP };
                let (dy, align) = match (end, left) {
                    (End::Upper, true) => (-GAP, Align2::LEFT_BOTTOM),
                    (End::Upper, false) => (-GAP, Align2::RIGHT_BOTTOM),
                    (End::Lower, true) => (GAP, Align2::LEFT_TOP),
                    (End::Lower, false) => (GAP, Align2::RIGHT_TOP),
                };
                ([pos2(area.left(), y), pos2(area.right(), y)], pos2(x, y + dy), align)
            }
        };
        self.line(&ends, end);
        self.label(at, align, &label);
    }

    fn line(&self, points: &[Pos2], end: End) {
        match end {
            End::Upper => {
                if let [from, to] = points {
                    self.painter.line_segment([*from, *to], self.stroke());
                }
            }
            End::Lower => {
                self.painter.extend(Shape::dashed_line(points, self.stroke(), DASH.0, DASH.1));
            }
        }
    }

    fn label(&self, at: Pos2, align: Align2, text: &str) {
        let font = self.tokens.type_scale.small.font_id();
        self.painter.text(at, align, text, font, self.ink);
    }

    /// An arrow at the edge that `limit` lies beyond, `before` the low end of its axis or past the high one. The lower
    /// and the upper of one column stand apart.
    fn arrow(&self, stand: Stands<'_>, (end, before): (End, bool), label: &str) {
        let area = self.area;
        let row = if end == End::Upper {
            0.0
        } else {
            self.tokens.type_scale.small.size + GAP
        };
        let (from, way, at, align) = match stand {
            Stands::Across(_) => {
                let (x, way, align) = if before {
                    (area.left(), -1.0, Align2::LEFT_CENTER)
                } else {
                    (area.right(), 1.0, Align2::RIGHT_CENTER)
                };
                let y = area.center().y + row;
                (pos2(x - way * ARROW, y), vec2(way * ARROW, 0.0), pos2(x - way * (ARROW + GAP), y), align)
            }
            Stands::Left(_) | Stands::Right(_) => {
                let left = matches!(stand, Stands::Left(_));
                let x = if left { area.left() + ARROW } else { area.right() - ARROW };
                let (y, way) = if before {
                    (area.bottom() - row, 1.0)
                } else {
                    (area.top() + row, -1.0)
                };
                let align = match (left, before) {
                    (true, true) => Align2::LEFT_BOTTOM,
                    (true, false) => Align2::LEFT_TOP,
                    (false, true) => Align2::RIGHT_BOTTOM,
                    (false, false) => Align2::RIGHT_TOP,
                };
                let toward = if left { GAP } else { -GAP };
                (pos2(x, y - way * ARROW), vec2(0.0, way * ARROW), pos2(x + toward, y), align)
            }
        };
        self.painter.arrow(from, way, self.stroke());
        self.label(at, align, label);
    }

    fn mask(&self, plot: &Plot, mask: &Mask) {
        let (across, column) = mask.columns();
        if plot.bottom.title.is_empty() || !holds(&plot.bottom, across) {
            return;
        }
        let left = holds(&plot.left, column).then_some((&plot.left, true));
        let right = plot.right.as_ref().filter(|right| holds(right, column)).map(|right| (right, false));
        let Some((_, across_factor)) = self.unit(across, &plot.bottom) else {
            return;
        };
        for (axis, at_left) in left.into_iter().chain(right) {
            let Some((_, up_factor)) = self.unit(column, axis) else {
                continue;
            };
            for (end, points) in [(End::Lower, mask.lower()), (End::Upper, mask.upper())] {
                let factors = (across_factor, up_factor);
                let edge = Edge { across: &plot.bottom.values, up: &axis.values, factors, points };
                self.edge(&edge, (end, at_left), &plot.bottom, axis);
            }
        }
    }

    fn edge(&self, edge: &Edge<'_>, (end, at_left): (End, bool), bottom: &PlotAxis, axis: &PlotAxis) {
        let (width, height) = (bottom.values.len_px, axis.values.len_px);
        let mut first = None;
        let (mut below, mut above, mut drawn) = (false, false, false);
        for pair in edge.points.windows(2).take(MASK_POINTS_MAX) {
            let [from, to] = pair else { continue };
            let (Some(from), Some(to)) = (edge.place(*from), edge.place(*to)) else {
                continue;
            };
            let Some([from, to]) = clipped([from, to], (width, height)) else {
                // beside the range across is no sign of being above or below it
                let inside = from.0.max(to.0) >= 0.0 && from.0.min(to.0) <= width;
                below |= inside && from.1 < 0.0;
                above |= inside && from.1 > height;
                continue;
            };
            let on_screen = |(x, y): (f64, f64)| {
                #[expect(clippy::cast_possible_truncation, reason = "clipped to the plot")]
                let place = pos2(self.area.left() + x as f32, self.area.bottom() - y as f32);
                place
            };
            let ends = [on_screen(from), on_screen(to)];
            self.line(&ends, end);
            first.get_or_insert(ends[0]);
            drawn = true;
        }
        let label = format!("mask {}", end.short());
        match first {
            Some(at) => {
                let align = if end == End::Upper { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP };
                self.label(at, align, &label);
            }
            None if !drawn && below != above => {
                let stand = if at_left { Stands::Left(axis) } else { Stands::Right(axis) };
                self.arrow(stand, (end, below), &label);
            }
            None => {}
        }
    }
}

/// One line of a mask with the axes it is drawn over.
struct Edge<'a> {
    across: &'a ValueAxis,
    up: &'a ValueAxis,
    /// From the units of the two columns into those of the axes.
    factors: (f64, f64),
    points: &'a [(f64, f64)],
}

impl Edge<'_> {
    /// Where a point is, in points from the low ends of the axes; `None` where an axis has no place for it.
    fn place(&self, (x, y): (f64, f64)) -> Option<(f64, f64)> {
        let place = (self.across.px(x * self.factors.0)?, self.up.px(y * self.factors.1)?);
        (place.0.is_finite() && place.1.is_finite()).then_some(place)
    }
}

/// The part of the segment `ends` within 0 to `size`, `None` where it has none.
fn clipped(ends: [(f64, f64); 2], (width, height): (f64, f64)) -> Option<[(f64, f64); 2]> {
    let [(x0, y0), (x1, y1)] = ends;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (rate, room) in [(-dx, x0), (dx, width - x0), (-dy, y0), (dy, height - y0)] {
        if rate == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if rate < 0.0 {
            from = from.max(room / rate);
        } else {
            to = to.min(room / rate);
        }
    }
    (from <= to).then(|| [(x0 + from * dx, y0 + from * dy), (x0 + to * dx, y0 + to * dy)])
}

/// What one check of a table found.
struct Found {
    outside: Outside,
    /// The rows outside each side of each limit, with the words for them, in the order of the limits.
    why: Why,
}

impl Found {
    fn words(&self) -> String {
        let rows = self.outside.rows.get();
        let outside = self.outside.outside.count().get();
        let unchecked = self.outside.unchecked.get();
        let mut words = match (rows, outside, unchecked) {
            (0, ..) => return "no rows to check".to_owned(),
            (_, 0, 0) => format!("all {rows} inside"),
            (_, 0, _) => format!("{} of {rows} inside", rows.saturating_sub(unchecked)),
            _ => format!("{outside} of {rows} outside"),
        };
        if unchecked > 0 {
            words.push_str(&format!(", {unchecked} not checked"));
        }
        words
    }
}

/// What the words for a row say, and the rows they are said of.
type Why = Vec<(String, RowSet)>;

/// `error` as a sentence short enough to show.
fn failed(error: ViewError) -> String {
    let text: String = error.to_string().chars().take(ERROR_CHARS_MAX).collect();
    sw_panels::shown(&text)
}

/// Checks `limits` against `table`; it waits for a disk. One more read for each side that has rows outside says which.
fn check(table: &dyn TableSource, limits: &Limits) -> Result<Found, String> {
    let outside = limits.outside(table).map_err(failed)?;
    let mut why = Why::new();
    if !outside.outside.is_empty() {
        let out = |index: usize| outside.found.get(index).is_some_and(|found| found.outside.get() > 0);
        for (_, limit) in limits.columns.iter().enumerate().take(LIMITS_MAX).filter(|(at, _)| out(*at)) {
            column_why(table, limit, &mut why)?;
        }
        let masks = limits.masks.iter().enumerate().take(LIMITS_MAX);
        for (_, mask) in masks.filter(|(at, _)| out(limits.columns.len() + at)) {
            mask_why(table, mask, &mut why)?;
        }
    }
    Ok(Found { outside, why })
}

/// Adds the rows below and above `limit`. Each side is checked as a limit of its own, so the rules are those of
/// [Limits::outside].
fn column_why(table: &dyn TableSource, limit: &ColumnLimit, why: &mut Why) -> Result<(), String> {
    let columns = table.columns();
    let column = columns.find(limit.column()).and_then(|at| columns.get(at));
    let unit = column.map_err(|error| failed(error.into()))?.unit.clone();
    let name = sw_panels::shown_name(limit.column());
    for (end, lower, upper) in [(End::Lower, limit.lower(), None), (End::Upper, None, limit.upper())] {
        let Some(value) = lower.or(upper) else { continue };
        let one = ColumnLimit::new(limit.column(), lower, upper).map_err(failed)?;
        let one = Limits { columns: vec![one], masks: Vec::new() };
        let rows = one.outside(table).map_err(failed)?.outside;
        why.push((format!("{name} {} {}", end.outside(), amount(value, &unit)), rows));
    }
    Ok(())
}

/// [column_why] for the two lines of a mask.
fn mask_why(table: &dyn TableSource, mask: &Mask, why: &mut Why) -> Result<(), String> {
    let (across, column) = mask.columns();
    let name = sw_panels::shown_name(column);
    for (end, lower, upper) in [(End::Lower, mask.lower(), &[][..]), (End::Upper, &[][..], mask.upper())] {
        if lower.is_empty() && upper.is_empty() {
            continue;
        }
        let one = Mask::new(across, column, lower.to_vec(), upper.to_vec()).map_err(failed)?;
        let one = Limits { columns: Vec::new(), masks: vec![one] };
        let rows = one.outside(table).map_err(failed)?.outside;
        why.push((format!("{name} {} the mask", end.outside()), rows));
    }
    Ok(())
}

/// The limits of a table checked against its rows, and again as it grows.
pub struct Checked {
    table: OpenTable,
    reading: Reading<Found>,
    found: Option<Found>,
    /// The rows there were when the last check was asked for, or that it read.
    seen: Option<RowCount>,
    failed: Option<String>,
}

impl Checked {
    /// Checks the limits of `table` through `reader`; a table without any is never read.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        Self {
            table,
            reading: Reading::new(reader),
            found: None,
            seen: None,
            failed: None,
        }
    }

    /// Takes what was read since the last call; call it once a frame. Never waits.
    pub fn poll(&mut self) {
        if self.table.limits.is_empty() {
            return;
        }
        match self.reading.poll() {
            Some(Ok(found)) => {
                self.seen = Some(found.outside.rows);
                self.found = Some(found);
                self.failed = None;
            }
            Some(Err(why)) => self.failed = Some(why),
            None => {}
        }
        let rows = self.table.source.row_count();
        if !self.reading.is_reading() && self.seen != Some(rows) {
            self.seen = Some(rows);
            let (source, limits) = (self.table.source.clone(), self.table.limits.clone());
            self.reading.ask(move || check(&*source, &limits));
        }
    }

    /// `2 of 24 outside` or `all 24 inside`, with the rows that could not be checked, for a line of the list and the
    /// foot of a tile; why the check failed, if the last one did. `None` for a table without limits, and before it was
    /// read. While a table grows, the words of the last check stay until the next one ends.
    pub fn words(&self) -> Option<String> {
        match &self.failed {
            Some(why) => Some(format!("limits not checked: {why}")),
            None => self.found.as_ref().map(Found::words),
        }
    }

    /// Why `row` is outside, in words for its mark: `gain above 6 dB`, the first of its limits in their order. `None`
    /// for a row inside, one not checked, and before the table was read. Never reads.
    pub fn why_outside(&self, row: RowIndex) -> Option<String> {
        let found = self.found.as_ref().filter(|found| found.outside.outside.contains(row))?;
        let why = found.why.iter().find(|(_, rows)| rows.contains(row));
        Some(why.map_or_else(|| "outside a limit".to_owned(), |(words, _)| words.clone()))
    }
}
