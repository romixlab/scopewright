//! What is drawn beside a robot (FILE-37): straight arrows, turned arrows and the pieces of a path, each of a mesh that is built
//! once and then only moved.

use egui::Color32;
use sw_poses_api::PosePoint;
use ve_view3d::glam::{Quat, Vec3};
use ve_view3d::{Part, Scene, shapes};

/// The meshes have no colour of their own: each part colours its own.
// spirit-level: allow(ui-colour-literal) white takes the colour of a part as it is, in every theme
const BARE: Color32 = Color32::WHITE;
/// How thick an arrow is, of the side of a square of the ground.
const ARROW: f32 = 0.05;
/// How thick a path is, of that side.
const PATH: f32 = 0.02;
/// How thick a turned arrow of the radius 1 is.
const CURVE: f32 = 0.08;
/// The longest arrow that is drawn, in squares of the ground.
const SQUARES_MAX: f32 = 20.0;

/// The meshes, by their places in the scene.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Guides {
    shaft: usize,
    head: usize,
    curve: usize,
    /// The side of a square of the ground, in metres.
    pub(crate) square: f32,
}

/// A line from a point: which way and how long, as the view counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    pub(crate) from: Vec3,
    /// Of the length 1.
    along: Vec3,
    /// In metres.
    length: f64,
}

impl Line {
    pub(crate) fn between(from: PosePoint, to: PosePoint) -> Self {
        let metres = |of: PosePoint| [of.x, of.y, of.z].map(|part| part.get());
        let start = metres(from);
        let mut by = metres(to);
        by.iter_mut().zip(start).for_each(|(by, start)| *by -= start);
        let start = Vec3::from_array(start.map(|part| part as f32));
        // by the largest part first, so that the square of no length is without an end
        let largest = by.iter().fold(0.0_f64, |most, part| most.max(part.abs()));
        if largest <= 0.0 {
            return Self { from: start, along: Vec3::Z, length: 0.0 };
        }
        let share = by.map(|part| part / largest);
        let size = share.iter().map(|part| part * part).sum::<f64>().sqrt();
        Self {
            from: start,
            along: Vec3::from_array(share.map(|part| (part / size) as f32)),
            length: largest * size,
        }
    }
}

/// How a line shows as an arrow.
pub(crate) struct Drawn {
    /// None where it is too short to see.
    pub(crate) parts: Vec<Part>,
    /// Where its value stands: at its tip, or at its foot where it is too short to see.
    pub(crate) label: Vec3,
    /// It is longer than it is drawn.
    pub(crate) is_cut: bool,
}

impl Guides {
    /// Adds the meshes to `scene`, for a ground whose squares have the side `square`, in metres.
    pub(crate) fn add(scene: &mut Scene, square: f32) -> Self {
        let first = scene.meshes.len();
        scene.meshes.push(shapes::arrow_shaft(BARE));
        scene.meshes.push(shapes::arrow_head(BARE));
        scene.meshes.push(shapes::curved_arrow(1.0, CURVE, shapes::THREE_QUARTERS, BARE));
        Self { shaft: first, head: first + 1, curve: first + 2, square }
    }

    /// How long `line` is drawn, and whether it is longer; `None` for one too short to see.
    fn length(&self, line: &Line) -> (Option<f32>, bool) {
        let longest = self.square * SQUARES_MAX;
        let is_cut = line.length > f64::from(longest);
        let length = if is_cut { longest } else { line.length as f32 };
        ((length >= self.square * ARROW).then_some(length), is_cut)
    }

    /// `line` as an arrow to its end.
    pub(crate) fn arrow(&self, line: &Line, colour: Color32) -> Drawn {
        let (length, is_cut) = self.length(line);
        let Some(length) = length else {
            return Drawn { parts: Vec::new(), label: line.from, is_cut };
        };
        let tip = line.from + line.along * length;
        let parts = Part::arrow(self.shaft, self.head, line.from, tip, self.square * ARROW);
        Drawn {
            parts: parts.map(|part| guide(part, colour)).to_vec(),
            label: tip,
            is_cut,
        }
    }

    /// `line` as the axis of a turned arrow, which goes counterclockwise as seen from the end of the line and has its length as
    /// the radius.
    pub(crate) fn turned(&self, line: &Line, colour: Color32) -> Drawn {
        let (radius, is_cut) = self.length(line);
        let Some(radius) = radius else {
            return Drawn { parts: Vec::new(), label: line.from, is_cut };
        };
        let turn = Quat::from_rotation_arc(Vec3::Z, line.along);
        let part = Part::mesh(self.curve).at(line.from).turned(turn).scaled(Vec3::splat(radius));
        Drawn {
            parts: vec![guide(part, colour)],
            label: line.from + turn * (Vec3::X * radius),
            is_cut,
        }
    }

    /// A piece of a path from `from` to `to`.
    pub(crate) fn piece(&self, (from, to): (Vec3, Vec3), colour: Color32) -> Part {
        let way = to - from;
        let turn = Quat::from_rotation_arc(Vec3::Z, way.normalize_or(Vec3::Z));
        let wide = self.square * PATH;
        guide(Part::mesh(self.shaft).at(from).turned(turn).scaled(Vec3::new(wide, wide, way.length())), colour)
    }
}

/// `part` in `colour`, never picked.
fn guide(part: Part, colour: Color32) -> Part {
    part.tinted(colour, 1.0).as_guide()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_poses_api::PoseLength;

    fn point([x, y, z]: [f64; 3]) -> PosePoint {
        let [x, y, z] = [x, y, z].map(PoseLength::bounded);
        PosePoint { x, y, z }
    }

    fn guides() -> Guides {
        Guides::add(&mut Scene::default(), 0.1)
    }

    #[test]
    fn an_arrow_ends_where_its_line_does() {
        let line = Line::between(point([1.0, 0.0, 0.0]), point([1.0, 0.03, -0.04]));
        assert!((line.length - 0.05).abs() < 1e-12, "{}", line.length);
        let drawn = guides().arrow(&line, Color32::RED);
        assert_eq!((drawn.parts.len(), drawn.is_cut), (2, false));
        assert!(drawn.label.distance(Vec3::new(1.0, 0.03, -0.04)) < 1e-6, "{}", drawn.label);
        assert!(drawn.parts.iter().all(|part| part.guide), "none is picked");
    }

    #[test]
    fn a_turned_arrow_has_its_length_as_the_radius_and_turns_about_the_line() {
        let down = Line::between(point([0.0, 1.0, 0.1]), point([0.0, 1.0, 0.0]));
        let drawn = guides().turned(&down, Color32::RED);
        let part = drawn.parts.first().expect("it is long enough");
        assert!((part.scale - Vec3::splat(0.1)).length() < 1e-6, "{}", part.scale);
        assert!((part.turn * Vec3::Z).distance(Vec3::NEG_Z) < 1e-6, "clockwise as seen from above");
    }

    #[test]
    fn one_too_short_is_a_dot_and_one_without_an_end_is_cut() {
        let short = Line::between(point([1.0, 2.0, 3.0]), point([1.0, 2.0, 3.001]));
        let drawn = guides().arrow(&short, Color32::RED);
        assert!(drawn.parts.is_empty());
        assert_eq!(drawn.label, Vec3::new(1.0, 2.0, 3.0));
        let long = Line::between(point([0.0; 3]), point([1e300, 1e300, 0.0]));
        let drawn = guides().arrow(&long, Color32::RED);
        assert!(drawn.is_cut);
        assert!((drawn.label.length() - 2.0).abs() < 1e-5, "{}", drawn.label);
    }
}
