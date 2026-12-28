//! The snapshot of a board as its file holds it, checked.
//!
//! The layout is that of `vz board pull`; keys that are not drawn here are passed over.

use crate::error::{PcbError, Why};
use crate::place::{Area, Degrees, Mm, Placement, Point, add_arc, circle};
use crate::source::Source;
use serde::Deserialize;
use std::collections::BTreeSet;
use toml::Spanned;

/// Most parts of a board.
const PARTS_MAX: usize = 10_000;
/// Most pads of a part.
const PADS_MAX: usize = 2_000;
/// Most bytes of a reference and of the number of a pad.
const REFERENCE_BYTES_MAX: usize = 64;
/// Most drilled holes and cutouts of a board, each.
const HOLES_MAX: usize = 1_000;
/// Most corners of an outline. Filling it takes the square of them.
const CORNERS_MAX: usize = 1_000;
/// Most lines, arcs, circles and polygons of a board.
const SHAPES_MAX: usize = 10_000;
/// Most corners of the polygons of a board.
const SHAPE_CORNERS_MAX: usize = 20_000;

/// The snapshot of a board.
#[derive(Deserialize)]
pub(crate) struct Snapshot {
    /// The name of the board's file.
    pub(crate) board: String,
    outline: Spanned<Loop>,
    #[serde(default)]
    cutout: Vec<Spanned<Loop>>,
    #[serde(default)]
    hole: Vec<Spanned<Drill>>,
    #[serde(default, rename = "footprint")]
    pub(crate) footprints: Vec<Footprint>,
}

/// A closed line of straight edges and arcs.
#[derive(Deserialize)]
struct Loop {
    start: Point,
    edges: Vec<Edge>,
}

#[derive(Deserialize)]
struct Edge {
    to: Point,
    /// A place on the arc; without one the edge is straight.
    mid: Option<Point>,
}

/// A drilled hole.
#[derive(Deserialize)]
pub(crate) struct Drill {
    pub(crate) at: Point,
    pub(crate) diameter: Mm,
}

/// The side of the board a part is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Side {
    #[default]
    Front,
    Back,
}

/// A part, its shapes around its own origin.
#[derive(Deserialize)]
pub(crate) struct Footprint {
    #[serde(rename = "ref")]
    pub(crate) reference: Spanned<String>,
    #[serde(default)]
    pub(crate) value: String,
    #[serde(default)]
    pub(crate) side: Side,
    at: Point,
    #[serde(default)]
    rotation: Degrees,
    body: Option<[Point; 2]>,
    #[serde(default)]
    outline: Vec<Point>,
    #[serde(default)]
    pub(crate) connector: bool,
    #[serde(default)]
    pub(crate) pads: Vec<Pad>,
    #[serde(default)]
    detail: Vec<Shape>,
}

/// A pad; its place and rotation are those in its part.
#[derive(Deserialize)]
pub(crate) struct Pad {
    pub(crate) number: Option<String>,
    at: Point,
    size: [Mm; 2],
    #[serde(default)]
    rotation: Degrees,
    drill: Option<Mm>,
    pub(crate) net: Option<String>,
}

/// A shape of the drawing of a part.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Shape {
    Line([Point; 2]),
    /// Its start, a place on it and its end.
    Arc([Point; 3]),
    Circle(Drill),
    /// Its corners; the last is joined to the first.
    Polygon(Vec<Point>),
}

/// Reads and checks a snapshot.
pub(crate) fn read(source: Source<'_>) -> Result<Snapshot, PcbError> {
    let snapshot: Snapshot = source.parse()?;
    source.at_most(snapshot.footprints.len(), PARTS_MAX, "parts")?;
    source.at_most(snapshot.hole.len(), HOLES_MAX, "holes")?;
    source.at_most(snapshot.cutout.len(), HOLES_MAX, "cutouts")?;
    check_board(source, &snapshot)?;
    check_parts(source, &snapshot.footprints)?;
    check_shapes(source, &snapshot.footprints)?;
    Ok(snapshot)
}

/// Whether the board itself can be drawn: its outline, its cutouts and its holes.
fn check_board(source: Source<'_>, snapshot: &Snapshot) -> Result<(), PcbError> {
    let outline = &snapshot.outline;
    outline.get_ref().check("the outline").map_err(|why| source.refuse(&outline.span(), why))?;
    for cutout in &snapshot.cutout {
        cutout.get_ref().check("a cutout").map_err(|why| source.refuse(&cutout.span(), why))?;
    }
    for hole in &snapshot.hole {
        if !hole.get_ref().is_sane() {
            return Err(source.refuse(&hole.span(), Why::BadNumber { what: "a hole" }));
        }
    }
    Ok(())
}

/// Whether the drawings of all `parts` together have no more shapes and corners than a board may.
fn check_shapes(source: Source<'_>, parts: &[Footprint]) -> Result<(), PcbError> {
    let shapes = || parts.iter().flat_map(|part| &part.detail);
    source.at_most(shapes().count(), SHAPES_MAX, "shapes")?;
    source.at_most(shapes().map(Shape::corners).sum(), SHAPE_CORNERS_MAX, "corners of polygons")
}

/// Whether every part can be drawn, and has a reference of its own.
fn check_parts(source: Source<'_>, parts: &[Footprint]) -> Result<(), PcbError> {
    let mut seen = BTreeSet::new();
    for part in parts {
        let refuse = |why| source.refuse(&part.reference.span(), why);
        part.check().map_err(refuse)?;
        let name = part.reference.get_ref();
        if !seen.insert(name) {
            return Err(refuse(Why::Twice { name: name.clone() }));
        }
    }
    Ok(())
}

impl Snapshot {
    pub(crate) fn outline(&self) -> Vec<Point> {
        self.outline.get_ref().points()
    }

    pub(crate) fn cutouts(&self) -> impl Iterator<Item = Vec<Point>> {
        self.cutout.iter().map(|cutout| cutout.get_ref().points())
    }

    pub(crate) fn holes(&self) -> impl Iterator<Item = &Drill> {
        self.hole.iter().map(Spanned::get_ref)
    }
}

impl Loop {
    fn check(&self, what: &'static str) -> Result<(), Why> {
        if self.edges.len() > CORNERS_MAX {
            return Err(Why::TooMany { what: "edges", most: CORNERS_MAX });
        }
        let mut places = self.edges.iter().flat_map(|edge| [Some(edge.to), edge.mid]).flatten();
        if !self.start.is_sane() || !places.all(Point::is_sane) {
            return Err(Why::BadNumber { what });
        }
        let points = self.points();
        if points.len() > CORNERS_MAX {
            return Err(Why::TooMany { what: "corners", most: CORNERS_MAX });
        }
        if is_shape(&points) { Ok(()) } else { Err(Why::BadShape { what }) }
    }

    /// Its corners, the arcs as short lines; the last corner is not the first again.
    fn points(&self) -> Vec<Point> {
        let mut points = vec![self.start];
        let mut from = self.start;
        for edge in &self.edges {
            match edge.mid {
                Some(over) => add_arc(&mut points, from, over, edge.to),
                None => points.push(edge.to),
            }
            from = edge.to;
        }
        if points.last() == points.first() {
            points.pop();
        }
        points.dedup();
        points
    }
}

/// Whether `points` cover something.
fn is_shape(points: &[Point]) -> bool {
    let area = Area::around(points.iter().copied());
    points.len() > 2 && area.is_some_and(|area| area.width().is_length() && area.height().is_length())
}

impl Drill {
    fn is_sane(&self) -> bool {
        self.at.is_sane() && self.diameter.is_length()
    }
}

impl Footprint {
    fn check(&self) -> Result<(), Why> {
        if self.pads.len() > PADS_MAX {
            return Err(Why::TooMany { what: "pads on a part", most: PADS_MAX });
        }
        let numbers = self.pads.iter().filter_map(|pad| pad.number.as_ref());
        if numbers.chain([self.reference.get_ref()]).any(|name| name.len() > REFERENCE_BYTES_MAX) {
            return Err(Why::TooMany {
                what: "bytes in a reference or a pin's number",
                most: REFERENCE_BYTES_MAX,
            });
        }
        if !self.at.is_sane() || !self.rotation.0.is_finite() {
            return Err(Why::BadNumber { what: "a part" });
        }
        if !self.pads.iter().all(Pad::is_sane) {
            return Err(Why::BadNumber { what: "a pad" });
        }
        if !self.detail.iter().all(Shape::is_sane) {
            return Err(Why::BadNumber { what: "a drawing" });
        }
        self.check_body()
    }

    fn check_body(&self) -> Result<(), Why> {
        let is_body = self.body.is_none_or(|[min, max]| min.is_sane() && max.is_sane() && min.x < max.x && min.y < max.y);
        if !is_body || !self.outline.iter().all(|p| p.is_sane()) {
            return Err(Why::BadNumber { what: "a body" });
        }
        if self.outline.len() > CORNERS_MAX {
            return Err(Why::TooMany { what: "corners of a body", most: CORNERS_MAX });
        }
        if !self.outline.is_empty() && !is_shape(&self.outline) {
            return Err(Why::BadShape { what: "a body" });
        }
        Ok(())
    }

    fn placement(&self) -> Placement {
        Placement::new(self.at, self.rotation)
    }

    /// Its middle, where a hole of the board makes it a mounting hole.
    pub(crate) fn at(&self) -> Point {
        self.at
    }

    /// The corners of the box around its body on the board; without a body, of the box around its pads.
    pub(crate) fn corners(&self) -> Option<[Point; 4]> {
        let drawn = self.body.map(|[min, max]| Area { min, max });
        let area = drawn
            .or_else(|| Area::around(self.outline.iter().copied()))
            .or_else(|| Area::around(self.pads.iter().flat_map(Pad::corners)))?;
        let placement = self.placement();
        Some(area.corners().map(|p| placement.onto(p)))
    }

    /// Whether it has a body, which something that is only a mark on the board has not.
    pub(crate) fn is_body(&self) -> bool {
        self.body.is_some() || !self.outline.is_empty()
    }

    /// Its real outline on the board: that of its drawing, or its box where it stands askew. Empty where `corners` tells
    /// all.
    pub(crate) fn outline(&self) -> Vec<Point> {
        let placement = self.placement();
        if !self.outline.is_empty() {
            return self.outline.iter().map(|p| placement.onto(*p)).collect();
        }
        let askew = self.corners().filter(|_| !placement.is_square());
        askew.map(Vec::from).unwrap_or_default()
    }

    /// Its line work on the board.
    pub(crate) fn lines(&self) -> impl Iterator<Item = Vec<Point>> {
        let placement = self.placement();
        self.detail.iter().map(move |shape| shape.points().into_iter().map(|p| placement.onto(p)).collect())
    }

    /// The corners of `pad`, one of its own, on the board.
    pub(crate) fn pad_corners(&self, pad: &Pad) -> [Point; 4] {
        let placement = self.placement();
        pad.corners().map(|p| placement.onto(p))
    }

    /// Whether each of its numbered pads is a round pin through the board.
    pub(crate) fn is_header(&self) -> bool {
        let mut numbered = self.pads.iter().filter(|pad| pad.number.is_some()).peekable();
        numbered.peek().is_some() && numbered.all(|pad| pad.drill.is_some() && pad.is_even())
    }
}

impl Pad {
    fn is_sane(&self) -> bool {
        let mut lengths = self.size.iter().chain(&self.drill);
        self.at.is_sane() && self.rotation.0.is_finite() && lengths.all(|length| length.is_length())
    }

    /// Whether it is as wide as high.
    fn is_even(&self) -> bool {
        let [width, height] = self.size;
        (width.0 - height.0).abs() < 0.01
    }

    /// Its corners in its part.
    fn corners(&self) -> [Point; 4] {
        let [width, height] = self.size.map(|length| length.0 / 2.0);
        let around = Area {
            min: Point { x: -width, y: -height },
            max: Point { x: width, y: height },
        };
        let placement = Placement::new(self.at, self.rotation);
        around.corners().map(|p| placement.onto(p))
    }
}

impl Shape {
    /// How many corners a polygon has; the other shapes have few.
    fn corners(&self) -> usize {
        match self {
            Self::Polygon(points) => points.len(),
            Self::Line(_) | Self::Arc(_) | Self::Circle(_) => 0,
        }
    }

    fn is_sane(&self) -> bool {
        match self {
            Self::Line(points) => points.iter().all(|p| p.is_sane()),
            Self::Arc(points) => points.iter().all(|p| p.is_sane()),
            Self::Circle(circle) => circle.is_sane(),
            Self::Polygon(points) => points.iter().all(|p| p.is_sane()),
        }
    }

    /// It as one line of straight pieces, in its part.
    fn points(&self) -> Vec<Point> {
        match self {
            Self::Line(points) => points.to_vec(),
            Self::Arc([from, over, to]) => {
                let mut line = vec![*from];
                add_arc(&mut line, *from, *over, *to);
                line
            }
            Self::Circle(Drill { at, diameter }) => circle(*at, *diameter),
            Self::Polygon(points) => points.iter().chain(points.first()).copied().collect(),
        }
    }
}
