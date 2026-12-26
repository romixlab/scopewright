//! Draws the curves of a plot. However many points were read, it adds about as many shapes as the plot is wide.

use super::read::Scene;
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2, vec2};
use eventfull_dataset_view::{Across, Curve, Drawn, Near, Place, PlotPoint, Side};
use std::collections::{BTreeMap, HashSet};
use ve_theme::Tokens;
use ww_si::Index;
use ww_si::units::Item;

/// The radius of a curve's mark, in points.
const MARK: f32 = 3.0;
/// The side of the square a dot takes: of those in one, one is drawn.
const DOT_CELL: f32 = 3.0;
/// The side of a dot of a cloud, in points.
const CLOUD_DOT: f32 = 2.0;
/// How far apart the marks on a line are, in points.
const MARKS_APART: f32 = 80.0;
/// How far the marks of one line are moved along from those of the line before, in points.
const MARKS_MOVED: f32 = 23.0;
/// How many points of width allow one mark; a cloud of more dots is one shape.
const WIDTH_PER_MARK: f32 = 4.0;
/// How wide a bar at a value of a column is, in points.
const BAR: f64 = 4.0;
/// The share of a row's place its bars take.
const BARS_SHARE: f64 = 0.8;
/// Half the width of the ends of an error bar, in points.
const CAP: f32 = 3.0;
/// The width in which error bars are drawn as one, in points.
const ERRORS_APART: f64 = 3.0;
/// How far outside the area a line is still drawn, so that its width and its joints there do not show.
const BEYOND: f64 = 16.0;
/// How strong a fine line is beside one at a number.
const FINE: f32 = 0.4;
/// The radius of the ring round the row that is picked, and round the one under the pointer.
pub(super) const PICKED_RING: f32 = 5.0;
pub(super) const POINTED_RING: f32 = 7.0;

/// The marks that tell curves apart without their colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mark {
    Circle,
    Square,
    Diamond,
    Up,
    Down,
    Cross,
    Plus,
}

impl Mark {
    const ALL: [Self; 7] = [
        Self::Circle,
        Self::Square,
        Self::Diamond,
        Self::Up,
        Self::Down,
        Self::Cross,
        Self::Plus,
    ];

    /// The mark of the curve `index`: with its colour, unlike that of 48 curves beside it.
    fn of(index: Index<Item, u64>) -> Self {
        let index = index.get() as usize;
        let place = (index + index / Self::ALL.len()) % Self::ALL.len();
        Self::ALL.into_iter().nth(place).unwrap_or(Self::Circle)
    }

    fn shape(self, at: Pos2, ink: Color32, width: f32) -> Shape {
        let corner = |x: f32, y: f32| at + vec2(x, y) * MARK;
        let filled = |corners: Vec<Pos2>| Shape::convex_polygon(corners, ink, Stroke::NONE);
        let crossed = |arms: [[Pos2; 2]; 2]| {
            let stroke = Stroke::new(width, ink);
            Shape::Vec(arms.map(|arm| Shape::line_segment(arm, stroke)).to_vec())
        };
        match self {
            Self::Circle => Shape::circle_filled(at, MARK, ink),
            Self::Square => Shape::rect_filled(Rect::from_center_size(at, Vec2::splat(MARK * 1.8)), 0.0, ink),
            Self::Diamond => filled(vec![corner(0.0, -1.3), corner(1.3, 0.0), corner(0.0, 1.3), corner(-1.3, 0.0)]),
            Self::Up => filled(vec![corner(0.0, -1.2), corner(1.2, 1.0), corner(-1.2, 1.0)]),
            Self::Down => filled(vec![corner(0.0, 1.2), corner(-1.2, -1.0), corner(1.2, -1.0)]),
            Self::Cross => crossed([[corner(-1.0, -1.0), corner(1.0, 1.0)], [corner(-1.0, 1.0), corner(1.0, -1.0)]]),
            Self::Plus => crossed([[corner(-1.2, 0.0), corner(1.2, 0.0)], [corner(0.0, -1.2), corner(0.0, 1.2)]]),
        }
    }
}

/// The colour of the curve `index`.
fn ink(tokens: &Tokens, index: Index<Item, u64>) -> Color32 {
    let colors = &tokens.colors;
    let inks = [colors.accent, colors.accent_alt].into_iter().chain(colors.cat.into_iter().rev());
    inks.cycle().nth(index.get() as usize % (2 + colors.cat.len())).unwrap_or(colors.accent)
}

/// Which of all curves drawn `curve` of `table` is.
pub(super) fn index(scene: &Scene, table: usize, curve: usize) -> Index<Item, u64> {
    Index::new((table * scene.spec.curves.len() + curve) as u64)
}

/// How the curve `index` looks, small, before its name in a legend.
pub(super) fn swatch(ui: &mut Ui, tokens: &Tokens, index: Index<Item, u64>) {
    let (rect, _) = ui.allocate_exact_size(vec2(MARK * 6.0, ui.spacing().interact_size.y), egui::Sense::hover());
    let ink = ink(tokens, index);
    ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(tokens.stroke.medium, ink));
    ui.painter().add(Mark::of(index).shape(rect.center(), ink, tokens.stroke.medium));
}

/// Where the bars of a curve stand.
#[derive(Clone, Copy)]
struct Bars {
    half: f64,
    /// From a row's place to the middle of its bar.
    shift: f64,
    /// Where they stand on: 0, or the end of the axis nearest to it, from the top.
    foot: f64,
}

/// The bars of `curve`; `None` for one drawn otherwise.
fn bars(scene: &Scene, curve: &Curve) -> Option<Bars> {
    let is_bars = |at: usize| scene.spec.curves.get(at).is_some_and(|curve| curve.drawn == Drawn::Bars);
    if !is_bars(curve.curve) {
        return None;
    }
    let plot = &scene.plot;
    let height = plot.size.height;
    let zero = plot.axis(curve.side)?.values.px(0.0).filter(|px| px.is_finite()).unwrap_or(0.0);
    let foot = height - zero.clamp(0.0, height);
    if scene.spec.across != Across::Rows {
        return Some(Bars { half: BAR / 2.0, shift: 0.0, foot });
    }
    let each = (0..scene.spec.curves.len()).filter(|at| is_bars(*at)).count();
    let before = (0..curve.curve).filter(|at| is_bars(*at)).count() + curve.table * each;
    let count = (each * scene.tables.all().count()).max(1) as f64;
    let room = (plot.bottom.values.px(1.0)? - plot.bottom.values.px(0.0)?) * BARS_SHARE;
    let own = room / count;
    // bars too narrow to stand side by side stand in one place
    Some(if own < 2.0 {
        Bars { half: room.max(1.0) / 2.0, shift: 0.0, foot }
    } else {
        Bars {
            half: own / 2.0,
            shift: (before as f64 + 0.5 - count / 2.0) * own,
            foot,
        }
    })
}

/// How far to the right of its place a point of `curve` of `table` is drawn: a bar beside others.
pub(super) fn shift(scene: &Scene, table: usize, curve: usize) -> f64 {
    let drawn = scene.plot.curves.iter().find(|drawn| drawn.table == table && drawn.curve == curve);
    drawn.and_then(|drawn| bars(scene, drawn)).map_or(0.0, |bars| bars.shift)
}

/// The point whose bar holds `at`.
pub(super) fn bar_at(scene: &Scene, at: Place) -> Option<Near> {
    scene.plot.curves.iter().find_map(|curve| {
        let bars = bars(scene, curve)?;
        let holds = |point: &&PlotPoint| {
            let (high, low) = (point.at.y.min(bars.foot), point.at.y.max(bars.foot));
            (point.at.x + bars.shift - at.x).abs() <= bars.half && (high..=low).contains(&at.y)
        };
        let point = curve.strokes.iter().flatten().find(holds)?;
        Some(Near { table: curve.table, curve: curve.curve, point: *point })
    })
}

/// Draws a scene over an area of the screen.
pub(super) struct Canvas<'a> {
    painter: Painter,
    area: Rect,
    scene: &'a Scene,
    tokens: &'a Tokens,
}

impl<'a> Canvas<'a> {
    pub(super) fn new(painter: &Painter, area: Rect, scene: &'a Scene, tokens: &'a Tokens) -> Self {
        Self {
            painter: painter.with_clip_rect(area.intersect(painter.clip_rect())),
            area,
            scene,
            tokens,
        }
    }

    /// Where `at` is on the screen.
    fn on_screen(&self, at: Place) -> Pos2 {
        // what is drawn lies within the area or a little beside it: a few thousand points, which an f32 holds
        self.area.min + vec2(at.x as f32, at.y as f32)
    }

    /// Whether `at` is in the area, or beside it by at most `beside` points.
    fn is_near(&self, at: Place, beside: f64) -> bool {
        let size = self.scene.plot.size;
        (-beside..=size.width + beside).contains(&at.x) && (-beside..=size.height + beside).contains(&at.y)
    }

    /// The lines of the ticks, below everything; between them the fine ones where `is_fine`.
    pub(super) fn grid(&self, is_fine: bool) {
        let stroke = Stroke::new(self.tokens.stroke.thin, self.tokens.colors.line);
        let plot = &self.scene.plot;
        let holds_left = self.scene.spec.curves.iter().any(|curve| curve.side == Side::Left);
        let axis = if holds_left { Some(&plot.left) } else { plot.right.as_ref() };
        if is_fine {
            let fine = Stroke::new(stroke.width, stroke.color.gamma_multiply(FINE));
            for at in &plot.bottom.fine {
                self.painter.vline(self.area.left() + *at as f32, self.area.y_range(), fine);
            }
            for at in axis.into_iter().flat_map(|axis| &axis.fine) {
                self.painter.hline(self.area.x_range(), self.area.top() + *at as f32, fine);
            }
        }
        for tick in plot.bottom.ticks.iter().filter(|_| self.scene.spec.across != Across::Rows) {
            self.painter.vline(self.area.left() + tick.at as f32, self.area.y_range(), stroke);
        }
        for tick in axis.into_iter().flat_map(|axis| &axis.ticks) {
            self.painter.hline(self.area.x_range(), self.area.top() + tick.at as f32, stroke);
        }
        let edge = Stroke::new(self.tokens.stroke.thin, self.tokens.colors.line_strong);
        self.painter.rect_stroke(self.area, 0.0, edge, StrokeKind::Inside);
    }

    /// Every curve, the first in front.
    pub(super) fn curves(&self) {
        for curve in self.scene.plot.curves.iter().rev() {
            let index = index(self.scene, curve.table, curve.curve);
            let ink = ink(self.tokens, index);
            self.errors(curve, ink);
            let drawn = self.scene.spec.curves.get(curve.curve).map(|curve| curve.drawn).unwrap_or_default();
            match drawn {
                Drawn::Line => {
                    self.line(curve, ink);
                    self.marks_along(curve, index, ink);
                }
                Drawn::Points => self.dots(curve, index, ink),
                Drawn::LineAndPoints => {
                    self.line(curve, ink);
                    self.dots(curve, index, ink);
                }
                Drawn::Bars => self.bars(curve, ink),
            }
        }
    }

    fn line(&self, curve: &Curve, ink: Color32) {
        let stroke = Stroke::new(self.tokens.stroke.medium, ink);
        let size = self.scene.plot.size;
        let from = Place { x: -BEYOND, y: -BEYOND };
        let to = Place { x: size.width + BEYOND, y: size.height + BEYOND };
        for points in &curve.strokes {
            if let [alone] = points.as_slice() {
                if self.is_near(alone.at, BEYOND) {
                    self.painter.circle_filled(self.on_screen(alone.at), CLOUD_DOT, ink);
                }
                continue;
            }
            for line in lines_within(points, from, to) {
                let line = line.into_iter().map(|at| self.on_screen(at)).collect();
                self.painter.add(Shape::line(line, stroke));
            }
        }
    }

    /// Marks here and there on a line, where there are several to tell apart.
    fn marks_along(&self, curve: &Curve, index: Index<Item, u64>, ink: Color32) {
        if self.scene.plot.curves.len() < 2 {
            return;
        }
        let moved = (index.get() as f32 * MARKS_MOVED) % MARKS_APART;
        let mut marked = HashSet::new();
        for point in curve.strokes.iter().flatten().filter(|point| self.is_near(point.at, 0.0)) {
            let at = self.on_screen(point.at);
            let along = at.x - self.area.left() - moved;
            if along >= 0.0 && marked.insert((along / MARKS_APART) as u32) {
                self.painter.add(Mark::of(index).shape(at, ink, self.tokens.stroke.medium));
            }
        }
    }

    fn dots(&self, curve: &Curve, index: Index<Item, u64>, ink: Color32) {
        let mut taken = HashSet::new();
        let mut dots = Vec::new();
        for point in curve.strokes.iter().flatten().filter(|point| self.is_near(point.at, f64::from(MARK))) {
            let at = self.on_screen(point.at);
            let cell = ((at.x / DOT_CELL) as i32, (at.y / DOT_CELL) as i32);
            if taken.insert(cell) {
                dots.push(at);
            }
        }
        if dots.len() as f32 <= self.area.width() / WIDTH_PER_MARK {
            self.painter
                .extend(dots.into_iter().map(|at| Mark::of(index).shape(at, ink, self.tokens.stroke.medium)));
            return;
        }
        let mut cloud = Mesh::default();
        for at in dots {
            cloud.add_colored_rect(Rect::from_center_size(at, Vec2::splat(CLOUD_DOT)), ink);
        }
        self.painter.add(Shape::mesh(cloud));
    }

    fn bars(&self, curve: &Curve, ink: Color32) {
        let Some(bars) = bars(self.scene, curve) else {
            return;
        };
        let height = self.scene.plot.size.height;
        let width = self.scene.plot.size.width;
        // bars that share a point of the screen are one, as high as the highest and as low as the lowest
        let mut merged: BTreeMap<i64, (f64, f64, f64)> = BTreeMap::new();
        for point in curve.strokes.iter().flatten() {
            let x = point.at.x + bars.shift;
            if !(-bars.half..=width + bars.half).contains(&x) {
                continue;
            }
            let (high, low) = (point.at.y.min(bars.foot).max(-BEYOND), point.at.y.max(bars.foot).min(height + BEYOND));
            let bar = merged.entry(x.floor() as i64).or_insert((x, high, low));
            *bar = (bar.0, bar.1.min(high), bar.2.max(low));
        }
        for (x, high, low) in merged.into_values() {
            let from = self.on_screen(Place { x: x - bars.half, y: high });
            let to = self.on_screen(Place { x: x + bars.half, y: low });
            self.painter.rect_filled(Rect::from_min_max(from, to), 0.0, ink);
        }
    }

    fn errors(&self, curve: &Curve, ink: Color32) {
        let height = self.scene.plot.size.height;
        let shift = bars(self.scene, curve).map_or(0.0, |bars| bars.shift);
        let mut merged: BTreeMap<i64, (f64, f64, f64)> = BTreeMap::new();
        for point in curve.strokes.iter().flatten() {
            let Some((top, foot)) = point.error else {
                continue;
            };
            let x = point.at.x + shift;
            if !(-BEYOND..=self.scene.plot.size.width + BEYOND).contains(&x) {
                continue;
            }
            let (top, foot) = (top.clamp(-BEYOND, height + BEYOND), foot.clamp(-BEYOND, height + BEYOND));
            let bar = merged.entry((x / ERRORS_APART).floor() as i64).or_insert((x, top, foot));
            *bar = (bar.0, bar.1.min(top), bar.2.max(foot));
        }
        // the ink of the text: a bar of the curve's own would hide its error
        let is_bars = self.scene.spec.curves.get(curve.curve).is_some_and(|curve| curve.drawn == Drawn::Bars);
        let stroke = Stroke::new(self.tokens.stroke.thin, if is_bars { self.tokens.colors.text } else { ink });
        let has_ends = merged.len() as f32 <= self.area.width() / (CAP * WIDTH_PER_MARK);
        for (x, top, foot) in merged.into_values() {
            let (top, foot) = (self.on_screen(Place { x, y: top }), self.on_screen(Place { x, y: foot }));
            self.painter.line_segment([top, foot], stroke);
            if has_ends {
                for end in [top, foot] {
                    self.painter.line_segment([end - vec2(CAP, 0.0), end + vec2(CAP, 0.0)], stroke);
                }
            }
        }
    }

    /// A ring round each of `places`, those that share a few points once.
    pub(super) fn rings(&self, places: impl Iterator<Item = Place>, radius: f32) {
        let stroke = Stroke::new(self.tokens.stroke.medium, self.tokens.colors.title);
        let mut taken = HashSet::new();
        for at in places.filter(|at| self.is_near(*at, 0.0)) {
            let at = self.on_screen(at);
            if taken.insert(((at.x / radius) as i32, (at.y / radius) as i32)) {
                self.painter.circle_stroke(at, radius, stroke);
            }
        }
    }

    /// A line through the plot at `x`, for the row under the pointer.
    pub(super) fn upright(&self, x: f64) {
        if self.is_near(Place { x, y: 0.0 }, 0.0) {
            let stroke = Stroke::new(self.tokens.stroke.thin, self.tokens.colors.text_muted);
            self.painter.vline(self.area.left() + x as f32, self.area.y_range(), stroke);
        }
    }

    /// The box that is dragged.
    pub(super) fn picking(&self, dragged: Rect) {
        self.painter.rect_filled(dragged, 0.0, self.tokens.colors.wash);
        let stroke = Stroke::new(self.tokens.stroke.thin, self.tokens.colors.title);
        self.painter.rect_stroke(dragged, 0.0, stroke, StrokeKind::Inside);
    }
}

/// The parts of the line through `points` within the box from `from` to `to`: an end far outside would leave no digits
/// of an `f32` for the rest.
fn lines_within(points: &[PlotPoint], from: Place, to: Place) -> Vec<Vec<Place>> {
    let mut lines: Vec<Vec<Place>> = Vec::new();
    for (start, end) in points.iter().zip(points.iter().skip(1)) {
        let Some((start, end)) = clipped(start.at, end.at, from, to) else {
            continue;
        };
        match lines.last_mut() {
            Some(line) if line.last() == Some(&start) => line.push(end),
            _ => lines.push(vec![start, end]),
        }
    }
    lines
}

/// The part of the line from `a` to `b` within the box (Liang and Barsky); `None` where it passes by.
fn clipped(a: Place, b: Place, from: Place, to: Place) -> Option<(Place, Place)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let (mut begin, mut end) = (0.0_f64, 1.0_f64);
    for (step, room) in [(-dx, a.x - from.x), (dx, to.x - a.x), (-dy, a.y - from.y), (dy, to.y - a.y)] {
        if step == 0.0 {
            if room < 0.0 {
                return None;
            }
        } else if step < 0.0 {
            begin = begin.max(room / step);
        } else {
            end = end.min(room / step);
        }
    }
    if begin > end {
        return None;
    }
    // an end inside stays the very same point, so the next part of the line goes on from it
    let first = if begin == 0.0 {
        a
    } else {
        Place { x: a.x + begin * dx, y: a.y + begin * dy }
    };
    let last = if end == 1.0 {
        b
    } else {
        Place { x: a.x + end * dx, y: a.y + end * dy }
    };
    Some((first, last))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::RowIndex;

    const FROM: Place = Place { x: 0.0, y: 0.0 };
    const TO: Place = Place { x: 10.0, y: 10.0 };

    fn points(places: &[(f64, f64)]) -> Vec<PlotPoint> {
        let point = |&(x, y): &(f64, f64)| PlotPoint { row: RowIndex::new(0), at: Place { x, y }, error: None };
        places.iter().map(point).collect()
    }

    fn within(places: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
        let lines = lines_within(&points(places), FROM, TO);
        lines.into_iter().map(|line| line.into_iter().map(|at| (at.x, at.y)).collect()).collect()
    }

    #[test]
    fn a_line_inside_stays_one() {
        assert_eq!(within(&[(1.0, 1.0), (2.0, 5.0), (3.0, 2.0)]), [vec![(1.0, 1.0), (2.0, 5.0), (3.0, 2.0)]]);
    }

    #[test]
    fn a_line_that_leaves_and_comes_back_is_two() {
        let lines = within(&[(1.0, 5.0), (3.0, 25.0), (5.0, 5.0)]);
        assert_eq!(lines, [vec![(1.0, 5.0), (1.5, 10.0)], vec![(4.5, 10.0), (5.0, 5.0)]]);
        assert!(within(&[(-5.0, 20.0), (20.0, 20.0)]).is_empty());
    }

    #[test]
    fn a_point_far_away_leaves_the_line_where_it_was() {
        let lines = within(&[(5.0, 5.0), (5.0, 1e300)]);
        assert_eq!(lines, [vec![(5.0, 5.0), (5.0, 10.0)]]);
    }

    #[test]
    fn curves_are_told_apart_without_colour_and_no_two_of_49_are_alike() {
        let first: Vec<_> = (0..7).map(|index| Mark::of(Index::new(index))).collect();
        assert!(first.iter().enumerate().all(|(at, mark)| !first.iter().skip(at + 1).any(|other| other == mark)));
        for tokens in [Tokens::dark(), Tokens::light()] {
            let looks: Vec<_> = (0..49).map(Index::new).map(|index| (ink(&tokens, index), Mark::of(index))).collect();
            assert!(looks.iter().enumerate().all(|(at, look)| !looks.iter().skip(at + 1).any(|other| other == look)));
        }
    }
}
