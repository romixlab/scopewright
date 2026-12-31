//! Shapes: the elements `<geom>`.

use super::compiler::Compiler;
use super::defaults::Styled;
use super::mesh::{Found, Mesh, Meshes};
use super::{from_z, turn};
use crate::error::{RobotError, Why};
use crate::notes::{Notes, What};
use crate::place::{Axis, Place, Position};
use crate::tree::{Form, Role, Shape};
use crate::units::{Metres, metres};

/// The last of the groups that are shown at first; those after it usually hold what only touches.
const SHOWN_GROUP_MAX: f64 = 2.0;

/// The shape in the frame of its element; `None` where it cannot be shown, which is noted.
pub(super) fn read(
    geom: &Styled<'_>,
    compiler: &Compiler<'_>,
    meshes: &Meshes<'_>,
    notes: &mut Notes,
) -> Result<Option<Shape>, RobotError> {
    let role = role(geom)?;
    let place = Place {
        at: geom.numbers("pos")?.map(Position::of).unwrap_or_default(),
        turn: turn::read(geom, compiler)?.unwrap_or_default(),
    };
    let kind = geom.attribute("type").unwrap_or("sphere");
    if kind == "mesh" {
        return Ok(mesh(geom, meshes)?.map(|mesh| Shape { place: place.then(mesh.place), form: mesh.form, role }));
    }
    let other = match kind {
        _ if geom.attribute("mesh").is_some() => "a simple shape fitted to a mesh",
        "hfield" | "sdf" => "a shape of the type hfield or sdf",
        _ => return simple(geom, kind, place).map(|(place, form)| Some(Shape { place, form, role })),
    };
    notes.tell(What::Setting { name: other }, geom.element);
    Ok(None)
}

/// The mesh that the element names; `None` where it cannot be shown.
fn mesh(geom: &Styled<'_>, meshes: &Meshes<'_>) -> Result<Option<Mesh>, RobotError> {
    let name = geom.attribute("mesh").ok_or_else(|| geom.element.refuse(Why::Missing { what: "mesh" }))?;
    match meshes.get(name) {
        Some(Found::Shown(mesh)) => Ok(Some(mesh.clone())),
        Some(Found::Hidden) => Ok(None),
        None => Err(geom.bad("mesh")),
    }
}

/// A shape said by its sizes. One that goes from a point to another has its place from these.
fn simple(geom: &Styled<'_>, kind: &str, place: Place) -> Result<(Place, Form), RobotError> {
    let sizes = geom.some_numbers::<3>("size")?;
    if sizes.iter().any(|size| *size < 0.0) {
        return Err(geom.bad("size"));
    }
    let (place, length) = along(geom, kind)?.map_or((place, None), |(place, length)| (place, Some(length)));
    Ok((place, form(kind, sizes, length).ok_or_else(|| geom.bad("type"))?))
}

/// What the shape is for, by its group and by what it touches.
fn role(geom: &Styled<'_>) -> Result<Role, RobotError> {
    let is_seen = geom.number("group")?.unwrap_or_default() <= SHOWN_GROUP_MAX;
    let touches = [geom.number("contype")?, geom.number("conaffinity")?];
    let is_touched = touches.iter().any(|mask| *mask != Some(0.0));
    Ok(match (is_seen, is_touched) {
        (true, true) => Role::Both,
        (true, false) => Role::Seen,
        (false, _) => Role::Touched,
    })
}

/// The place and the length of a shape that goes from one point to another.
fn along(geom: &Styled<'_>, kind: &str) -> Result<Option<(Place, f64)>, RobotError> {
    let Some([ax, ay, az, bx, by, bz]) = geom.numbers::<6>("fromto")? else {
        return Ok(None);
    };
    if !matches!(kind, "capsule" | "cylinder" | "box" | "ellipsoid") {
        return Err(geom.bad("fromto"));
    }
    // from the second to the first, as MuJoCo has it
    let [x, y, z] = [ax - bx, ay - by, az - bz];
    let turn = from_z(Axis::new([x, y, z]).ok_or_else(|| geom.bad("fromto"))?);
    let middle = [ax + bx, ay + by, az + bz].map(|sum| sum / 2.0);
    let length = (x * x + y * y + z * z).sqrt();
    Ok(Some((Place { at: Position::of(middle), turn }, length)))
}

/// The form of this kind; `None` for one that is not read. A file has half the lengths.
fn form(kind: &str, sizes: [f64; 3], along: Option<f64>) -> Option<Form> {
    let [a, b, c] = sizes;
    let whole = |half: f64| metres(2.0 * half);
    let radius = metres(a);
    let length = along.map_or_else(|| whole(b), metres);
    // between two points both sides across have the first size
    let [a, b, c] = along.map_or([a, b, c], |length| [a, a, length / 2.0]);
    let endless = |half: f64| Some(whole(half)).filter(|side| *side > Metres::default());
    Some(match kind {
        "sphere" => Form::Sphere { radius },
        "capsule" => Form::Capsule { radius, length },
        "cylinder" => Form::Cylinder { radius, length },
        "box" => Form::Box { sides: [a, b, c].map(whole) },
        "ellipsoid" => Form::Ellipsoid { radii: [a, b, c].map(metres) },
        "plane" => Form::Plane { sides: [endless(a), endless(b)] },
        _ => return None,
    })
}
