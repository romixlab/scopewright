//! Places on a board, and how they are turned.

use serde::Deserialize;
use std::f32::consts::TAU;

/// Straight pieces an arc is drawn with.
const ARC_PIECES: u8 = 12;
/// Straight pieces a circle is drawn with.
const CIRCLE_PIECES: u8 = 24;
/// The farthest a place may be from the board's origin.
const FAR: Mm = Mm(10_000.0);
/// Below this, twice the area of a triangle in square millimetres, its corners count as one straight line.
const FLAT: f32 = 1e-5;

/// A length in millimetres.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default, Deserialize)]
#[serde(transparent)]
pub struct Mm(pub f32);

impl Mm {
    /// Whether something on a board can be so long.
    pub(crate) fn is_length(self) -> bool {
        self > Self(0.0) && self <= FAR
    }
}

/// An angle in degrees.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(transparent)]
pub(crate) struct Degrees(pub f32);

/// A place in millimetres, x to the right and y down.
#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(from = "[f32; 2]")]
pub struct Point {
    /// To the right.
    pub x: f32,
    /// Down.
    pub y: f32,
}

impl From<[f32; 2]> for Point {
    fn from([x, y]: [f32; 2]) -> Self {
        Self { x, y }
    }
}

impl Point {
    pub(crate) fn is_sane(self) -> bool {
        // not a number is not near either
        self.x.abs() <= FAR.0 && self.y.abs() <= FAR.0
    }

    pub(crate) fn distance(self, to: Self) -> Mm {
        Mm((self.x - to.x).hypot(self.y - to.y))
    }

    /// The place at `angle` in radians on the circle of `radius` around this one.
    fn around(self, radius: f32, angle: f32) -> Self {
        Self {
            x: self.x + radius * angle.cos(),
            y: self.y + radius * angle.sin(),
        }
    }
}

/// A box with its sides along the axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Its corner at the top left.
    pub min: Point,
    /// Its corner at the bottom right.
    pub max: Point,
}

impl Area {
    /// The smallest box around `points`; `None` for no point.
    pub(crate) fn around(points: impl IntoIterator<Item = Point>) -> Option<Self> {
        points.into_iter().fold(None, |area: Option<Self>, p| {
            Some(area.map_or(Self { min: p, max: p }, |area| Self {
                min: Point { x: area.min.x.min(p.x), y: area.min.y.min(p.y) },
                max: Point { x: area.max.x.max(p.x), y: area.max.y.max(p.y) },
            }))
        })
    }

    /// Its middle.
    #[must_use]
    pub fn middle(&self) -> Point {
        Point {
            x: f32::midpoint(self.min.x, self.max.x),
            y: f32::midpoint(self.min.y, self.max.y),
        }
    }

    /// How wide it is.
    #[must_use]
    pub fn width(&self) -> Mm {
        Mm(self.max.x - self.min.x)
    }

    /// How high it is.
    #[must_use]
    pub fn height(&self) -> Mm {
        Mm(self.max.y - self.min.y)
    }

    pub(crate) fn corners(&self) -> [Point; 4] {
        let Self { min, max } = *self;
        [min, Point { x: max.x, y: min.y }, max, Point { x: min.x, y: max.y }]
    }
}

/// Adds the arc from `from` over `over` to `to` as short lines, without its start.
pub(crate) fn add_arc(line: &mut Vec<Point>, from: Point, over: Point, to: Point) {
    let (bx, by) = (over.x - from.x, over.y - from.y);
    let (cx, cy) = (to.x - from.x, to.y - from.y);
    let twice = 2.0 * (bx * cy - by * cx);
    if twice.abs() < FLAT {
        line.extend([over, to]);
        return;
    }
    let (b, c) = (bx * bx + by * by, cx * cx + cy * cy);
    let (dx, dy) = ((cy * b - by * c) / twice, (bx * c - cx * b) / twice);
    let middle = Point { x: from.x + dx, y: from.y + dy };
    let radius = dx.hypot(dy);
    let start = (-dy).atan2(-dx);
    let turned = |p: Point| ((p.y - middle.y).atan2(p.x - middle.x) - start).rem_euclid(TAU);
    let (half, whole) = (turned(over), turned(to));
    // the way round that passes the point on it
    let sweep = if half <= whole { whole } else { whole - TAU };
    let step = sweep / f32::from(ARC_PIECES);
    line.extend((1..ARC_PIECES).map(|k| middle.around(radius, start + step * f32::from(k))));
    line.push(to);
}

/// A circle as a closed line.
pub(crate) fn circle(middle: Point, diameter: Mm) -> Vec<Point> {
    let step = TAU / f32::from(CIRCLE_PIECES);
    let points = (0..=CIRCLE_PIECES).map(|k| middle.around(diameter.0 / 2.0, step * f32::from(k)));
    points.collect()
}

/// Where a part, or a pad of one, sits and how it is turned.
#[derive(Clone, Copy)]
pub(crate) struct Placement {
    at: Point,
    sin: f32,
    cos: f32,
}

impl Placement {
    pub(crate) fn new(at: Point, rotation: Degrees) -> Self {
        let (sin, cos) = rotation.0.to_radians().sin_cos();
        Self { at, sin, cos }
    }

    /// Where the part's own point `p` is on the board: `KiCad` turns counterclockwise.
    pub(crate) fn onto(&self, p: Point) -> Point {
        Point {
            x: self.at.x + p.x * self.cos + p.y * self.sin,
            y: self.at.y - p.x * self.sin + p.y * self.cos,
        }
    }

    /// Whether the sides of a box stay along the axes.
    pub(crate) fn is_square(&self) -> bool {
        self.sin.abs() < FLAT || self.cos.abs() < FLAT
    }
}

/// By how much a board is turned, clockwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Turn {
    #[default]
    None,
    Quarter,
    Half,
    ThreeQuarters,
}

impl Turn {
    pub(crate) fn of(degrees: u16) -> Option<Self> {
        Some(match degrees {
            0 => Self::None,
            90 => Self::Quarter,
            180 => Self::Half,
            270 => Self::ThreeQuarters,
            _ => return None,
        })
    }
}

/// How a board is looked at: from which side, how it is turned, and where its corner goes.
#[derive(Clone, Copy)]
pub(crate) struct View {
    is_back: bool,
    turn: Turn,
    shift: Point,
}

impl View {
    /// The view that puts the corner of what `outline` covers at 0, 0.
    pub(crate) fn new(outline: &[Point], is_back: bool, turn: Turn) -> Self {
        let there = Self { is_back, turn, shift: Point::default() };
        let corner = Area::around(outline.iter().map(|p| there.of(*p))).map_or(Point::default(), |area| area.min);
        Self { shift: Point { x: -corner.x, y: -corner.y }, ..there }
    }

    /// Where the board's place `p` is in the picture.
    pub(crate) fn of(&self, p: Point) -> Point {
        let x = if self.is_back { -p.x } else { p.x };
        let (x, y) = match self.turn {
            Turn::None => (x, p.y),
            Turn::Quarter => (-p.y, x),
            Turn::Half => (-x, -p.y),
            Turn::ThreeQuarters => (p.y, -x),
        };
        Point { x: x + self.shift.x, y: y + self.shift.y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn is_near(a: Point, b: Point) -> bool {
        a.distance(b) < Mm(0.001)
    }

    #[test]
    fn an_arc_passes_the_point_on_it() {
        for over in [point(0.0, -1.0), point(0.0, 1.0)] {
            let mut line = Vec::new();
            add_arc(&mut line, point(-1.0, 0.0), over, point(1.0, 0.0));
            assert_eq!(line.len(), 12);
            assert!(line.iter().any(|p| is_near(*p, over)), "{line:?} misses {over:?}");
            assert!(line.iter().all(|p| (p.distance(point(0.0, 0.0)).0 - 1.0).abs() < 0.001));
        }
    }

    #[test]
    fn an_arc_of_three_points_in_a_row_is_a_line() {
        let mut line = Vec::new();
        add_arc(&mut line, point(0.0, 0.0), point(1.0, 0.0), point(2.0, 0.0));
        assert_eq!(line, [point(1.0, 0.0), point(2.0, 0.0)]);
    }

    #[test]
    fn a_part_is_turned_counterclockwise() {
        let placed = Placement::new(point(10.0, 10.0), Degrees(90.0));
        assert!(is_near(placed.onto(point(1.0, 0.0)), point(10.0, 9.0)));
        assert!(placed.is_square());
        assert!(!Placement::new(point(0.0, 0.0), Degrees(45.0)).is_square());
    }

    #[test]
    fn a_view_puts_the_corner_at_zero() {
        // 4 wide and 2 high, with a mark near its corner at the top left
        let outline = [point(1.0, 1.0), point(5.0, 1.0), point(5.0, 3.0), point(1.0, 3.0)];
        let mark = |is_back, degrees| View::new(&outline, is_back, Turn::of(degrees).unwrap()).of(point(1.5, 1.0));
        assert_eq!(mark(false, 0), point(0.5, 0.0));
        assert_eq!(mark(false, 90), point(2.0, 0.5));
        assert_eq!(mark(false, 180), point(3.5, 2.0));
        assert_eq!(mark(false, 270), point(0.0, 3.5));
        assert_eq!(mark(true, 0), point(3.5, 0.0));
        assert_eq!(Turn::of(45), None);
    }
}
