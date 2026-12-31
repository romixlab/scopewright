//! Limits as lines in a plot, as marks beside rows and in words (DATA-10).

use crate::open::OpenTable;
use crate::reading::{Reader, Reading};
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use eventfull_dataset::{Columns, RowCount, RowIndex, RowSet, TableSource, Unit};
use eventfull_dataset_view::{ColumnLimit, Limits, Mask, Outside, Plot, PlotAxis, Scale, ValueAxis, ViewError};
use std::fmt::Display;
use ve_theme::Tokens;

/// The most limits, and the most masks, that are drawn and that say why a row is outside. A table may carry any number;
/// the count of rows outside takes all of them, and a plot says where it draws only these.
const LIMITS_MAX: usize = 64;
/// A line of a mask with more points than this in the range shown is thinned to the first, lowest, highest and last of
/// each column of pixels.
const MASK_THIN_ABOVE: usize = 4096;
/// The length across of a piece of a mask's line on a log axis, in points, and the most pieces of one segment.
const PIECE: f64 = 4.0;
const PIECES_MAX: f64 = 512.0;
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
/// at or below 0 has no place on a log axis. A mask is drawn only over its own across column, straight in values as it
/// is checked, so it bends on a log axis. Of more than 64 limits, or masks, the first 64 are drawn, and the plot says
/// so.
///
/// A limit is in the unit of its column in `columns`, which its label writes, and is converted into the unit of its
/// axis. One of a column that is not in `columns`, or whose unit does not go with the axis', is not drawn.
pub fn lines(painter: &Painter, area: Rect, plot: &Plot, columns: &Columns, limits: &Limits) {
    let ctx = painter.ctx();
    let tokens = Tokens::of(ctx, ctx.theme());
    let painter = painter.with_clip_rect(area);
    let left = held(&plot.left, columns);
    let right = plot.right.as_ref().map_or_else(Vec::new, |right| held(right, columns));
    let draw = Draw {
        painter,
        area,
        columns,
        left,
        right,
        ink: tokens.colors.warn,
        tokens: &tokens,
    };
    for limit in limits.columns.iter().take(LIMITS_MAX) {
        draw.column(plot, limit);
    }
    for mask in limits.masks.iter().take(LIMITS_MAX) {
        draw.mask(plot, mask);
    }
    if limits.columns.len() > LIMITS_MAX || limits.masks.len() > LIMITS_MAX {
        let at = pos2(area.center().x, area.top() + GAP);
        draw.label(at, Align2::CENTER_TOP, &format!("only the first {LIMITS_MAX} limits are drawn"));
    }
}

/// The names an axis' title holds, without its unit: `gain, phase` of `gain, phase (°)`.
fn names(axis: &PlotAxis) -> &str {
    let unit = format!(" ({})", axis.unit);
    match axis.title.strip_suffix(&unit) {
        Some(names) if !axis.unit.is_none() => names,
        _ => &axis.title,
    }
}

/// The columns that stand on a side axis. Its title joins their names with `, `, which a name may hold too, so the
/// title is taken apart into names that `columns` has, the longest first.
fn held<'a>(axis: &PlotAxis, columns: &'a Columns) -> Vec<&'a str> {
    let title = names(axis);
    let mut starts = vec![0];
    starts.extend(title.match_indices(", ").map(|(at, comma)| at + comma.len()));
    // for each start from which the rest is names, the first of them; the last start first
    let mut found: Vec<(usize, &str)> = Vec::new();
    for &start in starts.iter().rev() {
        let rest = title.get(start..).unwrap_or_default();
        let fits = |name: &&str| match rest.strip_prefix(name) {
            Some("") => true,
            Some(after) if after.starts_with(", ") => {
                let next = start + name.len() + 2;
                found.iter().any(|(at, _)| *at == next)
            }
            _ => false,
        };
        let longest = columns.iter().map(|column| column.name.as_str()).filter(fits).max_by_key(|name| name.len());
        found.extend(longest.map(|name| (start, name)));
    }
    let mut held = Vec::new();
    let mut at = 0;
    while let Some((_, name)) = found.iter().find(|(start, _)| *start == at) {
        held.push(*name);
        at += name.len() + 2;
    }
    held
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
    /// The names of the columns at the left and at the right.
    left: Vec<&'a str>,
    right: Vec<&'a str>,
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
        if self.left.contains(&limit.column()) {
            stands.push(Stands::Left(&plot.left));
        }
        if let Some(right) = plot.right.as_ref().filter(|_| self.right.contains(&limit.column())) {
            stands.push(Stands::Right(right));
        }
        // where the rows lie across, the bottom axis has no title; else it is of one column
        if !plot.bottom.title.is_empty() && names(&plot.bottom) == limit.column() {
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
        let name = self.name_before(stand, column);
        let label = format!("{name}{} {}", end.short(), amount(value, unit));
        if along < 0.0 || along > axis.values.len_px {
            self.arrow(stand, (end, along < 0.0), &label);
            return;
        }
        #[expect(clippy::cast_possible_truncation, reason = "a place inside the plot")]
        let along = along as f32;
        let (ends, at, align) = self.places(stand, end, along);
        self.line(&ends, end);
        self.label(at, align, &label);
    }

    /// The name a label begins with where several columns share the axis, with a space after it; else nothing.
    fn name_before(&self, stand: Stands<'_>, column: &str) -> String {
        let sharing = match stand {
            Stands::Left(_) => self.left.len(),
            Stands::Right(_) => self.right.len(),
            Stands::Across(_) => 1,
        };
        if sharing > 1 {
            format!("{} ", sw_panels::shown_name(column))
        } else {
            String::new()
        }
    }

    /// The ends of the line that stands `along` its axis, and where its label goes.
    fn places(&self, stand: Stands<'_>, end: End, along: f32) -> ([Pos2; 2], Pos2, Align2) {
        let area = self.area;
        match stand {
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
        }
    }

    fn line(&self, points: &[Pos2], end: End) {
        match end {
            End::Upper => {
                if let [from, to] = points {
                    self.painter.line_segment([*from, *to], self.stroke());
                } else {
                    self.painter.add(Shape::line(points.to_vec(), self.stroke()));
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
        if plot.bottom.title.is_empty() || names(&plot.bottom) != across {
            return;
        }
        let left = self.left.contains(&column).then_some((&plot.left, true));
        let right = plot.right.as_ref().filter(|_| self.right.contains(&column)).map(|right| (right, false));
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
                self.edge(edge.run(), (end, at_left), axis);
            }
        }
    }

    fn edge(&self, run: Run, (end, at_left): (End, bool), axis: &PlotAxis) {
        let label = format!("mask {}", end.short());
        let mut first = None;
        for path in &run.paths {
            let on_screen = |&(x, y): &(f64, f64)| {
                #[expect(clippy::cast_possible_truncation, reason = "within the plot")]
                let place = pos2(self.area.left() + x as f32, self.area.bottom() - y as f32);
                place
            };
            let points: Vec<_> = path.iter().map(on_screen).collect();
            self.line(&points, end);
            first = first.or(points.first().copied());
        }
        if let Some(at) = first {
            let align = if end == End::Upper { Align2::LEFT_BOTTOM } else { Align2::LEFT_TOP };
            self.label(at, align, &label);
        } else if run.below != run.above {
            let stand = if at_left { Stands::Left(axis) } else { Stands::Right(axis) };
            self.arrow(stand, (end, run.below), &label);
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

/// The parts of a line of a mask that are seen, in points from the low ends of the axes, and on which side of the range
/// shown the rest lies.
#[derive(Default)]
struct Run {
    paths: Vec<Vec<(f64, f64)>>,
    below: bool,
    above: bool,
}

impl Edge<'_> {
    fn run(&self) -> Run {
        let across = (self.across.range.lo, self.across.range.hi);
        let up = (self.up.range.lo, self.up.range.hi);
        let every = (f64::NEG_INFINITY, f64::INFINITY);
        let mut run = Run::default();
        // the end of the last piece in values, where the next one goes on
        let mut last = None;
        for pair in self.near(across).windows(2) {
            let [from, to] = pair else { continue };
            if let Some(seen) = clipped([*from, *to], (across, up)) {
                if last != Some(seen[0]) {
                    run.paths.push(Vec::new());
                }
                last = Some(seen[1]);
                if let Some(path) = run.paths.last_mut() {
                    self.pieces(seen, path);
                }
            } else if let Some([(_, a), (_, b)]) = clipped([*from, *to], (across, every)) {
                let has_place = self.up.share(a.max(b)).is_some();
                run.below |= has_place && a.max(b) < up.0;
                run.above |= a.min(b) > up.1;
            }
        }
        run
    }

    /// The points in the range `across` shows and one beyond each end, in the units of the axes; thinned if many.
    fn near(&self, across: (f64, f64)) -> Vec<(f64, f64)> {
        let (fx, fy) = self.factors;
        let from = self.points.partition_point(|point| point.0 * fx < across.0).saturating_sub(1);
        let to = self.points.partition_point(|point| point.0 * fx <= across.1).saturating_add(1);
        let near = self.points.get(from..to.min(self.points.len())).unwrap_or_default();
        let scaled = near.iter().map(|point| (point.0 * fx, point.1 * fy));
        if near.len() <= MASK_THIN_ABOVE {
            return scaled.collect();
        }
        self.thinned(&scaled.collect::<Vec<_>>())
    }

    /// The first, lowest, highest and last point of each column of pixels, in their order.
    fn thinned(&self, points: &[(f64, f64)]) -> Vec<(f64, f64)> {
        let column = |point: &(f64, f64)| self.across.px(point.0).map(f64::floor);
        let mut kept = Vec::new();
        for of_one in points.chunk_by(|a, b| column(a) == column(b)) {
            let by_height = |a: &(usize, &(f64, f64)), b: &(usize, &(f64, f64))| a.1.1.total_cmp(&b.1.1);
            let lowest = of_one.iter().enumerate().min_by(by_height).map_or(0, |(at, _)| at);
            let highest = of_one.iter().enumerate().max_by(by_height).map_or(0, |(at, _)| at);
            let mut places = [0, lowest, highest, of_one.len().saturating_sub(1)];
            places.sort_unstable();
            for (at, place) in places.iter().enumerate() {
                if at == 0 || places.get(at - 1) != Some(place) {
                    kept.extend(of_one.get(*place));
                }
            }
        }
        kept
    }

    /// Adds to `path` the places of a segment that is within both ranges. It is straight in values, as the check takes
    /// it, so on a log axis it is cut into pieces.
    fn pieces(&self, [from, to]: [(f64, f64); 2], path: &mut Vec<(f64, f64)>) {
        let (Some(start), Some(end)) = (self.across.px(from.0), self.across.px(to.0)) else {
            return;
        };
        let straight = self.across.scale == Scale::Linear && self.up.scale == Scale::Linear;
        let count = if straight {
            1.0
        } else {
            ((end - start).abs() / PIECE).ceil().clamp(1.0, PIECES_MAX)
        };
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "1 to PIECES_MAX")]
        let count = count as u32;
        let first = u32::from(!path.is_empty());
        for step in first..=count {
            let share = f64::from(step) / f64::from(count);
            let (x, share) = match step {
                0 => (from.0, 0.0),
                _ if step == count => (to.0, 1.0),
                _ => {
                    let x = self.across.value(start + (end - start) * share);
                    let along = (x - from.0) / (to.0 - from.0);
                    (x, if along.is_finite() { along } else { share })
                }
            };
            let y = from.1 + (to.1 - from.1) * share;
            path.extend(self.across.px(x).zip(self.up.px(y)));
        }
    }
}

/// The part of the segment `ends` within the two ranges, `None` where it has none. An end within them stays as it is.
fn clipped(ends: [(f64, f64); 2], (across, up): ((f64, f64), (f64, f64))) -> Option<[(f64, f64); 2]> {
    let [(x0, y0), (x1, y1)] = ends;
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for (rate, room) in [(-dx, x0 - across.0), (dx, across.1 - x0), (-dy, y0 - up.0), (dy, up.1 - y0)] {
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
    // rounding must not take a cut end out of the ranges: a log axis has no place below its low end at 0
    let at = |share: f64| {
        let point = match share {
            _ if share <= 0.0 => (x0, y0),
            _ if share >= 1.0 => (x1, y1),
            _ => (x0 + share * dx, y0 + share * dy),
        };
        (point.0.clamp(across.0, across.1), point.1.clamp(up.0, up.1))
    };
    (from <= to).then(|| [at(from), at(to)])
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

/// One side of one limit or mask: the words for a row outside it, and that side as limits of its own.
struct OneSide {
    words: String,
    limits: Limits,
}

/// Each side of each limit, the columns first and then the masks, the order of [Outside::found].
fn sides(table: &dyn TableSource, limits: &Limits) -> Result<Vec<OneSide>, String> {
    let columns = table.columns();
    let mut sides = Vec::new();
    for limit in &limits.columns {
        let column = columns.find(limit.column()).and_then(|at| columns.get(at));
        let unit = column.map_err(|error| failed(error.into()))?.unit.clone();
        let name = sw_panels::shown_name(limit.column());
        for (end, lower, upper) in [(End::Lower, limit.lower(), None), (End::Upper, None, limit.upper())] {
            let Some(value) = lower.or(upper) else { continue };
            let one = ColumnLimit::new(limit.column(), lower, upper).map_err(failed)?;
            let words = format!("{name} {} {}", end.outside(), amount(value, &unit));
            sides.push(OneSide { words, limits: Limits { columns: vec![one], masks: Vec::new() } });
        }
    }
    for mask in &limits.masks {
        let (across, column) = mask.columns();
        let name = sw_panels::shown_name(column);
        for (end, lower, upper) in [(End::Lower, mask.lower(), &[][..]), (End::Upper, &[][..], mask.upper())] {
            if lower.is_empty() && upper.is_empty() {
                continue;
            }
            let one = Mask::new(across, column, lower.to_vec(), upper.to_vec()).map_err(failed)?;
            let words = format!("{name} {} the mask", end.outside());
            sides.push(OneSide { words, limits: Limits { columns: Vec::new(), masks: vec![one] } });
        }
    }
    Ok(sides)
}

/// Checks `limits` against `table`; it waits for a disk. One read counts every side of every limit as a limit of its
/// own, so the rules are those of [Limits::outside]. Where several sides have rows outside, one more read each says
/// which rows are whose.
fn check(table: &dyn TableSource, limits: &Limits) -> Result<Found, String> {
    let sides = sides(table, limits)?;
    let all = Limits {
        columns: sides.iter().flat_map(|side| side.limits.columns.iter().cloned()).collect(),
        masks: sides.iter().flat_map(|side| side.limits.masks.iter().cloned()).collect(),
    };
    let outside = all.outside(table).map_err(failed)?;
    let out: Vec<_> = sides
        .into_iter()
        .zip(&outside.found)
        .filter(|(_, found)| found.outside.get() > 0)
        .map(|(side, _)| side)
        .take(LIMITS_MAX * 2)
        .collect();
    let why = match out.as_slice() {
        [only] => vec![(only.words.clone(), outside.outside.clone())],
        several => {
            let rows = |side: &OneSide| -> Result<(String, RowSet), String> {
                Ok((side.words.clone(), side.limits.outside(table).map_err(failed)?.outside))
            };
            several.iter().map(rows).collect::<Result<_, _>>()?
        }
    };
    Ok(Found { outside, why })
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
