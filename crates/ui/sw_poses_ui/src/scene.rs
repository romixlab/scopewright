//! The robot as `ve_view3d` draws it: one mesh for each part, built off the window's thread, and where each part is.
//!
//! The part of the view with the number of a robot's part is that part, also where it has no shape. The ground and the axes come
//! after them.

use crate::guides::Guides;
use crate::rows::{Row, State};
use crate::wizard::Ghost;
use egui::Color32;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_mesh::{Limits, Triangle, Unit, UpAxis};
use sw_poses::meshes::{drawn, file_of, read};
use sw_poses::moment::Moment;
use sw_robot::{FilePath, Folder, Form, Metres, Place, Placed, Position, Robot, Turn};
use ve_theme::Tokens;
use ve_view3d::glam::{Affine3A, Quat, Vec3};
use ve_view3d::{Bounds, Mark, Mesh, Model, Part, Scene, shapes};
use ww_si::Count;

/// Most triangles of one mesh; a larger one is drawn coarse.
const MESH_TRIANGLES_MAX: Count<Triangle, u32> = Count::new(100_000);
/// Most triangles of one robot; over it the largest meshes are drawn coarse, then shapes are left out.
const ROBOT_TRIANGLES_MAX: Count<Triangle, u32> = Count::new(1_000_000);
/// Corners around a round shape.
const AROUND: usize = 32;
/// Rings of a ball.
const RINGS: usize = 16;
/// Squares of the ground from its middle to its edge.
const SQUARES: f32 = 10.0;
/// How far a robot without a shape reaches for the ground under it, in metres.
const BARE_REACH: f32 = 1.0;

/// The colours the shapes are built with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Colours {
    /// Of a shape whose file gives none.
    pub(crate) part: Color32,
    pub(crate) ground: Color32,
}

/// A robot, ready to draw.
pub(crate) struct Built {
    pub(crate) model: Model,
    /// The mesh of each part of the robot; `None` for one without a shape.
    pub(crate) meshes: Vec<Option<usize>>,
    /// The mesh of the axes.
    axes: usize,
    /// The meshes of the arrows and of the path.
    pub(crate) guides: Guides,
    /// What is drawn other than its file has it, a line each.
    pub(crate) said: Vec<String>,
    /// How large a square of the ground is, in words.
    pub(crate) square: String,
    /// The radius of a ball around the root that holds the robot as its file draws it, in metres.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) reach: f32,
}

/// How a part looks beside its own colours.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tints {
    pub(crate) unknown: Color32,
    pub(crate) beyond: Color32,
    pub(crate) lit: Color32,
}

/// A mesh file as it is drawn.
struct Loaded {
    mesh: Arc<sw_mesh::Mesh>,
    is_coarse: bool,
}

/// The meshes `robot` shows, by their files; what does not read is told in `said`.
fn load(robot: &Robot, folder: &dyn Folder, said: &mut Vec<String>) -> BTreeMap<FilePath, Loaded> {
    let mut uses: BTreeMap<FilePath, usize> = BTreeMap::new();
    for path in robot.parts().iter().flat_map(drawn).filter_map(|shape| file_of(&shape.form)) {
        *uses.entry(path.clone()).or_default() += 1;
    }
    let mut all = BTreeMap::new();
    for path in uses.keys() {
        match read(folder, path, &Limits::default()) {
            Ok(mesh) => {
                // a robot file counts the numbers of a mesh in metres unless the mesh says its unit
                let mesh = mesh.in_metres(mesh.unit().unwrap_or(Unit::METRE), UpAxis::Z);
                let is_coarse = mesh.triangles().len() > MESH_TRIANGLES_MAX.get() as usize;
                let mesh = if is_coarse { mesh.coarse() } else { mesh };
                all.insert(path.clone(), Loaded { mesh: Arc::new(mesh), is_coarse });
            }
            Err(why) => said.push(format!("the mesh {path} is not drawn: {why}")),
        }
    }
    let count = |loaded: &Loaded, path: &FilePath| loaded.mesh.triangles().len() * uses.get(path).copied().unwrap_or(1);
    let mut total: usize = all.iter().map(|(path, loaded)| count(loaded, path)).sum();
    while total > ROBOT_TRIANGLES_MAX.get() as usize {
        let largest = all
            .iter_mut()
            .filter(|(_, loaded)| !loaded.is_coarse)
            .max_by_key(|(path, loaded)| count(loaded, path));
        let Some((path, loaded)) = largest else { break };
        total -= count(loaded, path);
        *loaded = Loaded { mesh: Arc::new(loaded.mesh.coarse()), is_coarse: true };
        total += count(loaded, path);
    }
    let coarse = all.iter().filter(|(_, loaded)| loaded.is_coarse);
    said.extend(coarse.map(|(path, _)| format!("the mesh {path} is drawn coarse: it has too many triangles for this view")));
    all
}

/// Builds what the parts of `robot` look like, their meshes out of `folder`. It may wait for the disk and work for long, so it is
/// called off the window's thread.
pub(crate) fn build(robot: &Robot, folder: &dyn Folder, colours: Colours) -> Built {
    let mut said = Vec::new();
    let loaded = load(robot, folder, &mut said);
    let mut scene = Scene::default();
    let mut left = ROBOT_TRIANGLES_MAX.get() as usize;
    let (mut endless, mut too_many) = (0_usize, 0_usize);
    let mut meshes = Vec::with_capacity(robot.parts().len());
    for part in robot.parts() {
        let mut whole = Mesh::default();
        for shape in drawn(part) {
            let Some((mesh, scale)) = shape_of(&shape.form, &loaded, colours.part) else {
                endless += usize::from(matches!(shape.form, Form::Plane { .. }));
                continue;
            };
            if mesh.triangles.len() > left {
                too_many += 1;
                continue;
            }
            left -= mesh.triangles.len();
            let (at, turn) = placed(shape.place);
            whole.append(&mesh, &Affine3A::from_scale_rotation_translation(scale, turn, at));
        }
        meshes.push((!whole.triangles.is_empty()).then(|| {
            scene.meshes.push(whole);
            scene.meshes.len() - 1
        }));
    }
    if endless > 0 {
        said.push(format!("{endless} planes without an end are not drawn"));
    }
    if too_many > 0 {
        said.push(format!("{too_many} shapes are not drawn: the robot has too many triangles for this view"));
    }
    let bounds = bounds_of(robot, &scene, &meshes);
    let size = size_of(&bounds);
    let step = step_for(size);
    scene.lines.push(shapes::grid(step * SQUARES, step, colours.ground));
    let axes = scene.meshes.len();
    scene.meshes.push(shapes::axes(Vec3::splat(step), step * 0.04));
    let guides = Guides::add(&mut scene, step);
    Built {
        model: Model::new(scene),
        meshes,
        axes,
        guides,
        said,
        square: square(step),
        #[cfg(not(target_arch = "wasm32"))]
        reach: reach_of(&bounds),
    }
}

/// The mesh of `form` and how it is scaled; `None` for a plane without an end, and for a file that did not read.
fn shape_of(form: &Form, loaded: &BTreeMap<FilePath, Loaded>, colour: Color32) -> Option<(Mesh, Vec3)> {
    let own = |mesh| Some((mesh, Vec3::ONE));
    match form {
        Form::Box { sides } => {
            let half = Vec3::from_array(sides.map(short)) * 0.5;
            own(shapes::cuboid(-half, half, colour))
        }
        Form::Sphere { radius } => own(shapes::uv_sphere(Vec3::ZERO, short(*radius), AROUND, RINGS, colour)),
        Form::Cylinder { radius, length } => own(cylinder((short(*radius), short(*length)), colour)),
        Form::Capsule { radius, length } => {
            let (radius, length) = (short(*radius), short(*length));
            let mut whole = cylinder((radius, length), colour);
            for end in [-0.5, 0.5] {
                let ball = shapes::uv_sphere(Vec3::Z * (end * length), radius, AROUND, RINGS, colour);
                whole.append(&ball, &Affine3A::IDENTITY);
            }
            own(whole)
        }
        Form::Ellipsoid { radii } => Some((shapes::uv_sphere(Vec3::ZERO, 1.0, AROUND, RINGS, colour), Vec3::from_array(radii.map(short)))),
        Form::Plane { sides: [Some(x), Some(y)] } => {
            let half = Vec3::new(short(*x), short(*y), 0.0) * 0.5;
            own(plane(half, colour))
        }
        Form::Plane { .. } => None,
        Form::Mesh { path, scale } => {
            let scale = Vec3::from_array(scale.map(|side| side as f32));
            let is_mirrored = scale.x * scale.y * scale.z < 0.0;
            Some((of_file(&loaded.get(path)?.mesh, colour, is_mirrored), scale))
        }
    }
}

/// `length` in metres, as the view counts.
fn short(length: Metres) -> f32 {
    length.get() as f32
}

fn cylinder((radius, length): (f32, f32), colour: Color32) -> Mesh {
    shapes::cylinder(Vec3::Z * (-0.5 * length), radius, length, AROUND, colour)
}

/// A flat piece seen from both sides, `half` its size.
fn plane(half: Vec3, colour: Color32) -> Mesh {
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| Vec3::new(half.x * x, half.y * y, 0.0));
    let positions = corners.iter().chain(&corners).copied().collect();
    let normals = [Vec3::Z; 4].into_iter().chain([Vec3::NEG_Z; 4]).collect();
    Mesh::single_face(positions, normals, vec![[0, 1, 2], [0, 2, 3], [4, 6, 5], [4, 7, 6]], colour)
}

/// A mesh of a file as the view takes it, each of its parts a face in its colour. One that `is_mirrored` by its scale has its
/// triangles the other way round, so that they still face outside.
fn of_file(mesh: &sw_mesh::Mesh, colour: Color32, is_mirrored: bool) -> Mesh {
    let mut face_of_triangle = vec![0; mesh.triangles().len()];
    let mut face_colors = vec![colour];
    for part in mesh.parts() {
        if let Some(own) = part.colour
            && let Some(triangles) = face_of_triangle.get_mut(part.triangles.clone())
        {
            triangles.fill(face_colors.len() as u32);
            face_colors.push(Color32::from_rgb(own.r, own.g, own.b));
        }
    }
    let turned = |[a, b, c]: [u32; 3]| if is_mirrored { [a, c, b] } else { [a, b, c] };
    Mesh {
        positions: mesh.positions().iter().copied().map(Vec3::from_array).collect(),
        normals: mesh.normals().iter().copied().map(Vec3::from_array).collect(),
        triangles: mesh.triangles().iter().copied().map(turned).collect(),
        face_of_triangle,
        face_colors,
    }
}

/// Where `place` is, and how it is turned.
pub(crate) fn placed(place: Place) -> (Vec3, Quat) {
    let [w, x, y, z] = place.turn.wxyz().map(|part| part as f32);
    (Vec3::new(short(place.at.x), short(place.at.y), short(place.at.z)), Quat::from_xyzw(x, y, z, w))
}

/// The box around the robot as its file draws it.
fn bounds_of(robot: &Robot, scene: &Scene, meshes: &[Option<usize>]) -> Bounds {
    let pose = robot.pose(&[]).expect("no value is none that does not fit");
    let mut all = Bounds::EMPTY;
    for (mesh, place) in meshes.iter().zip(pose.parts()) {
        let Some(own) = mesh.and_then(|mesh| scene.meshes.get(mesh)).map(Mesh::bounds).filter(|own| !own.is_empty()) else {
            continue;
        };
        let (at, turn) = placed(drawn_at(*place).0);
        own.corners().into_iter().for_each(|corner| all.add(at + turn * corner));
    }
    all
}

/// How far a robot in the box `all` reaches from its root along an axis, in metres.
fn size_of(all: &Bounds) -> f32 {
    if all.is_empty() {
        BARE_REACH
    } else {
        all.min.abs().max(all.max.abs()).max_element()
    }
}

/// The radius of the ball around the root that holds the box `all`, in metres.
#[cfg(not(target_arch = "wasm32"))]
fn reach_of(all: &Bounds) -> f32 {
    if all.is_empty() {
        return BARE_REACH;
    }
    all.corners().into_iter().map(Vec3::length).fold(0.0, f32::max)
}

/// Where a part is drawn, and whether that is known.
pub(crate) fn drawn_at(place: Placed) -> (Place, bool) {
    match place {
        Placed::Known(place) => (place, true),
        Placed::Unknown { drawn, .. } => (drawn, false),
    }
}

/// The side of a square of the ground under a robot of `size`, both in metres: 1, 2 or 5 of a power of ten.
fn step_for(size: f32) -> f32 {
    let wanted = f64::from(size) / 4.0;
    if !wanted.is_finite() || wanted <= 0.0 {
        return 0.1;
    }
    let power = 10_f64.powf(wanted.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().find(|step| step * power >= wanted * 0.999).unwrap_or(10.0);
    (step * power) as f32
}

/// How large a square with a side of `step` metres is, in words.
pub(crate) fn square(step: f32) -> String {
    let step = f64::from(step);
    // the steps are 1, 2 or 5 of a power of ten, so three digits write each
    let told = |number: f64| {
        let text = format!("{number:.3}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    if step >= 0.999 {
        format!("{} m", told(step))
    } else {
        format!("{} mm", told(step * 1_000.0))
    }
}

impl Built {
    /// The parts of the view: those of `robot` where `moment` has them, then the ground and the axes. Without a moment, and where
    /// nobody knows how the base is turned, no place is known, and the robot stands as its file draws it. `lit` is the row whose
    /// part is pointed at.
    pub(crate) fn parts(&self, robot: &Robot, moment: Option<&Moment>, (rows, lit): (&[Row], Option<usize>), tints: Tints) -> Vec<Part> {
        let rest;
        let (pose, base, is_based) = match moment {
            Some(moment) => {
                let is_based = !matches!(moment.told().base, Some(sw_poses_api::BaseAt::NoValue { .. }));
                (moment.pose(), moment.turn(), is_based)
            }
            None => {
                rest = robot.pose(&[]).expect("no value is none that does not fit");
                (&rest, None, false)
            }
        };
        let base = Place { at: Position::default(), turn: base.unwrap_or(Turn::NONE) };
        let row_of = |part: usize| rows.iter().position(|row| row.part == Some(part));
        let own = self.meshes.iter().zip(pose.parts()).enumerate().map(|(nth, (mesh, place))| {
            let (place, is_known) = drawn_at(*place);
            let (at, turn) = placed(base.then(place));
            let part = Part { mesh: *mesh, ..Part::default() }.at(at).turned(turn);
            let row = row_of(nth);
            let is_beyond = row
                .and_then(|row| rows.get(row))
                .is_some_and(|row| matches!(row.state, State::Held { beyond: Some(_), .. }));
            let part = if row.is_some() && row == lit {
                part.tinted(tints.lit, 0.6)
            } else if !(is_known && is_based) {
                part.tinted(tints.unknown, 0.9)
            } else if is_beyond {
                part.tinted(tints.beyond, 0.6)
            } else {
                part
            };
            if is_known && is_based { part } else { part.see_through(0.4) }
        });
        let ground = Part::lines(0).as_guide();
        let axes = Part::mesh(self.axes).as_guide();
        own.chain([ground, axes]).collect()
    }

    /// The parts of `robot` that the joint `name` moves, as `ghost` has them: see-through, in `colour`, and never picked. They come
    /// after those of [Self::parts].
    pub(crate) fn ghost(&self, robot: &Robot, (ghost, name): (&Ghost, &str), colour: Color32) -> Vec<Part> {
        let base = Place { at: Position::default(), turn: ghost.turn.unwrap_or(Turn::NONE) };
        let moved = moved_by(robot, name);
        let places = self.meshes.iter().zip(ghost.pose.parts()).zip(moved);
        let shown = places.filter_map(|((mesh, place), is_moved)| Some((mesh.filter(|_| is_moved)?, *place)));
        let part = |(mesh, place)| {
            let (at, turn) = placed(base.then(drawn_at(place).0));
            Part::mesh(mesh).at(at).turned(turn).tinted(colour, 0.8).see_through(0.45).as_guide()
        };
        shown.map(part).collect()
    }
}

/// Of each part of `robot`, whether the joint `name` moves it.
fn moved_by(robot: &Robot, name: &str) -> Vec<bool> {
    let at = |part: sw_robot::PartIndex| usize::from(part.get());
    let mut moved = vec![false; robot.parts().len()];
    // a joint may stand before the one it hangs on: once more until nothing is new, at most once for each joint
    for _ in robot.joints() {
        let mut is_new = false;
        for joint in robot.joints() {
            let is_moved = joint.name.as_deref() == Some(name) || moved.get(at(joint.parent)).copied().unwrap_or_default();
            if let Some(child) = moved.get_mut(at(joint.child)).filter(|child| is_moved && !**child) {
                *child = true;
                is_new = true;
            }
        }
        if !is_new {
            break;
        }
    }
    moved
}

/// The colours a robot is built with under `tokens`.
pub(crate) fn colours_of(tokens: &Tokens) -> Colours {
    Colours {
        part: tokens.colors.text_muted,
        ground: tokens.colors.line_strong,
    }
}

/// The tints of its parts under `tokens`.
pub(crate) fn tints_of(tokens: &Tokens) -> Tints {
    Tints {
        unknown: tokens.colors.off,
        beyond: tokens.colors.crit,
        lit: tokens.colors.accent,
    }
}

/// The words at the parts `parts` of the robot: how far each joint of `rows` is beyond its limits, and the names of the one `lit` and of
/// those `selected`.
pub(crate) fn marks(parts: &[Part], (rows, lit): (&[Row], Option<usize>), selected: &[usize], tints: Tints) -> Vec<Mark> {
    let told = rows.iter().enumerate().filter_map(|(nth, row)| {
        let at = parts.get(row.part?)?.position;
        let is_selected = selected.contains(&nth);
        let name = if is_selected {
            format!("{} (selected)", row.name)
        } else {
            row.name.clone()
        };
        match &row.state {
            State::Held { beyond: Some(beyond), .. } => {
                let text = format!("{name} {}", crate::rows::beyond_text(*beyond));
                Some(Mark::point(at, text).color(tints.beyond))
            }
            _ if is_selected || Some(nth) == lit => Some(Mark::point(at, name).color(tints.lit)),
            _ => None,
        }
    });
    told.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_poses::fixtures::{BRACKET_FILE, SHOWN_ARM_FILE};
    use sw_robot::MemoryFolder;

    const COLOURS: Colours = Colours { part: Color32::GRAY, ground: Color32::DARK_GRAY };
    const TINTS: Tints = Tints {
        unknown: Color32::GRAY,
        beyond: Color32::RED,
        lit: Color32::GREEN,
    };

    fn path(text: &str) -> FilePath {
        FilePath::new(text).expect("a path")
    }

    fn arm(files: &[(&str, &str)]) -> (Robot, MemoryFolder) {
        let mut folder = MemoryFolder::new(None);
        for (name, text) in files {
            folder.put(path(name), text.as_bytes().to_vec());
        }
        let robot = sw_robot::read(&folder, &path("arm.urdf")).expect("a robot").robot;
        (robot, folder)
    }

    #[test]
    fn a_square_of_the_ground_is_a_round_length() {
        assert_eq!(square(step_for(1.0)), "500 mm");
        assert_eq!(square(step_for(0.4)), "100 mm");
        assert_eq!(square(step_for(30.0)), "10 m");
        assert_eq!(square(step_for(0.0)), "100 mm");
    }

    #[test]
    fn a_part_of_the_view_is_the_part_of_the_robot_with_its_number() {
        let (robot, folder) = arm(&[("arm.urdf", SHOWN_ARM_FILE), ("parts/bracket.stl", BRACKET_FILE)]);
        let built = build(&robot, &folder, COLOURS);
        assert_eq!(built.said, Vec::<String>::new());
        let parts = built.parts(&robot, None, (&[], None), TINTS);
        assert_eq!(parts.len(), robot.parts().len() + 2, "the ground and the axes");
        assert!(parts.iter().rev().take(2).all(|part| part.guide), "neither is picked");
        assert!(
            parts.iter().take(robot.parts().len()).all(|part| part.opacity < 1.0),
            "no place is known without a playhead"
        );
    }

    #[test]
    fn the_ghost_is_what_hangs_on_the_joint() {
        let (robot, folder) = arm(&[("arm.urdf", SHOWN_ARM_FILE), ("parts/bracket.stl", BRACKET_FILE)]);
        let built = build(&robot, &folder, COLOURS);
        let names = |joint: &str| {
            let moved = moved_by(&robot, joint);
            let names = robot.parts().iter().zip(moved).filter(|(_, is_moved)| *is_moved);
            names.filter_map(|(part, _)| part.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(names("elbow"), ["lower", "hand", "finger"]);
        assert_eq!(names("shoulder").len(), 5, "all but the foot");
        let pose = robot.pose(&[]).expect("no value is none that does not fit");
        let ghost = built.ghost(&robot, (&Ghost { pose, turn: None }, "elbow"), Color32::GREEN);
        assert_eq!(ghost.len(), 3);
        assert!(ghost.iter().all(|part| part.guide), "none is picked");
    }

    #[test]
    fn a_mesh_that_is_gone_is_told_and_the_rest_is_drawn() {
        // a mesh that was never there is left out as the robot is read; this one went after that
        let (robot, _) = arm(&[("arm.urdf", SHOWN_ARM_FILE), ("parts/bracket.stl", BRACKET_FILE)]);
        let built = build(&robot, &MemoryFolder::new(None), COLOURS);
        assert_eq!(built.said.len(), 1, "{:?}", built.said);
        assert!(built.said.iter().all(|line| line.contains("parts/bracket.stl")));
        assert!(built.meshes.iter().flatten().count() > 1, "the other shapes");
    }
}
