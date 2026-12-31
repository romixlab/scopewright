//! URDF: links and joints by name, in metres and radians.

use crate::build::Builder;
use crate::error::{RobotError, Why};
use crate::file_path::{FilePath, told};
use crate::folder::{Folder, FolderError};
use crate::notes::{Notes, What};
use crate::place::{Axis, Place, Position, Turn};
use crate::tree::{Follow, Form, Joint, JointIndex, Kind, Part, PartIndex, Robot, Role, Shape, SlideMost, Span, TurnMost};
use crate::units::{Metres, metres, radians};
use crate::xml::El;
use exact_units::Fixed;
use std::collections::HashMap;

/// The names a mesh in a package starts with.
const PACKAGES: [&str; 2] = ["package://", "model://"];
/// Elements that hold settings of other programs, which may look like expressions.
const FOREIGN: [&str; 3] = ["gazebo", "transmission", "ros2_control"];

/// Whether an error of the parser says that the file is for xacro: it uses the prefix without declaring it.
pub(crate) fn is_xacro(why: &roxmltree::Error) -> bool {
    matches!(why, roxmltree::Error::UnknownNamespace(prefix, _) if prefix == "xacro")
}

/// The robot in the element `<robot>`.
pub(crate) fn read(root: El<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Robot, RobotError> {
    refuse_xacro(root)?;
    for other in root.children().filter(|element| !matches!(element.tag(), "link" | "joint")) {
        notes.unread(other);
    }
    let mut robot = Builder::new(root.attribute("name").map(str::to_owned));
    let mut names = Names::default();
    for link in of_tag(root, "link") {
        let part = part(link, folder, notes)?;
        let index = robot.part(part).map_err(|why| link.refuse(Why::Tree(why)))?;
        names.parts.entry(link.needed("name")?).or_insert(index);
    }
    joints(root, names, &mut robot, notes)?;
    robot
        .finish()
        .map_err(|why| RobotError { file: root.file().clone(), line: None, why: Why::Tree(why) })
}

fn of_tag<'a>(root: El<'a>, tag: &'static str) -> impl Iterator<Item = El<'a>> {
    root.children().filter(move |element| element.tag() == tag)
}

/// Adds the joints; one may name another that comes after it.
fn joints<'a>(root: El<'a>, mut names: Names<'a>, robot: &mut Builder, notes: &mut Notes) -> Result<(), RobotError> {
    for (number, joint) in (0_u16..=u16::MAX).zip(of_tag(root, "joint")) {
        names.joints.entry(joint.needed("name")?).or_insert(JointIndex::new(number));
    }
    for element in of_tag(root, "joint") {
        let joint = joint(element, &names, notes)?;
        robot.joint(joint).map_err(|why| element.refuse(Why::Tree(why)))?;
    }
    Ok(())
}

/// The parts and joints of a file by name. Of two with one name the first counts here; the tree refuses them later.
#[derive(Default)]
struct Names<'a> {
    parts: HashMap<&'a str, PartIndex>,
    joints: HashMap<&'a str, JointIndex>,
}

/// Refuses a file with something of xacro left in it. An expanded file may still declare the namespace.
fn refuse_xacro(root: El<'_>) -> Result<(), RobotError> {
    let is_expression = |value: &str| value.contains("${") || value.contains("$(");
    if root.attributes().any(is_expression) {
        return Err(root.refuse(Why::Xacro));
    }
    for top in root.children() {
        let is_foreign = FOREIGN.contains(&top.tag());
        for element in top.all() {
            let is_xacro = element.namespace().is_some_and(|namespace| namespace.contains("xacro"));
            if is_xacro || !is_foreign && element.attributes().any(is_expression) {
                return Err(element.refuse(Why::Xacro));
            }
        }
    }
    Ok(())
}

fn part(link: El<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Part, RobotError> {
    let mut shapes = Vec::new();
    for element in link.children() {
        let role = match element.tag() {
            "visual" => Role::Seen,
            "collision" => Role::Touched,
            _ => {
                notes.unread(element);
                continue;
            }
        };
        shapes.extend(shape(element, role, folder, notes)?);
    }
    Ok(Part { name: Some(link.needed("name")?.to_owned()), shapes })
}

/// The shape of a `<visual>` or `<collision>`; `None` where it cannot be shown, which is noted.
fn shape(element: El<'_>, role: Role, folder: &dyn Folder, notes: &mut Notes) -> Result<Option<Shape>, RobotError> {
    for other in element.children().filter(|child| !matches!(child.tag(), "origin" | "geometry")) {
        notes.unread(other);
    }
    let geometry = element.child("geometry").ok_or_else(|| element.refuse(Why::Missing { what: "geometry" }))?;
    for other in geometry.children().skip(1) {
        notes.unread(other);
    }
    let shape = geometry.children().next().ok_or_else(|| geometry.refuse(Why::Missing { what: "a shape" }))?;
    let place = origin(element)?;
    Ok(form(shape, folder, notes)?.map(|form| Shape { place, form, role }))
}

/// The `<origin>` in the element: none is right there and not turned.
fn origin(element: El<'_>) -> Result<Place, RobotError> {
    let Some(origin) = element.child("origin") else {
        return Ok(Place::default());
    };
    let at = origin.numbers("xyz")?.map(Position::of).unwrap_or_default();
    let turn = origin.numbers::<3>("rpy")?.map(|angles| Turn::roll_pitch_yaw(angles.map(radians)));
    Ok(Place { at, turn: turn.unwrap_or_default() })
}

/// The shape; `None` where it cannot be shown, which is noted.
fn form(shape: El<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Option<Form>, RobotError> {
    let radius = || size::<1>(shape, "radius").map(|[radius]| radius);
    let length = || size::<1>(shape, "length").map(|[length]| length);
    let form = match shape.tag() {
        "box" => size(shape, "size").map(|sides| Form::Box { sides }),
        "sphere" => radius().map(|radius| Form::Sphere { radius }),
        "cylinder" => radius().and_then(|radius| length().map(|length| Form::Cylinder { radius, length })),
        "capsule" => radius().and_then(|radius| length().map(|length| Form::Capsule { radius, length })),
        "mesh" => return mesh(shape, folder, notes),
        _ => {
            notes.unread(shape);
            return Ok(None);
        }
    };
    form.map(Some)
}

/// Lengths that have to be there and are not below 0.
fn size<const N: usize>(shape: El<'_>, name: &'static str) -> Result<[Metres; N], RobotError> {
    let value = shape.needed(name)?;
    let numbers = shape.numbers::<N>(name)?.filter(|numbers| numbers.iter().all(|number| *number >= 0.0));
    numbers.map(|numbers| numbers.map(metres)).ok_or_else(|| shape.bad(name, value))
}

fn mesh(shape: El<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Option<Form>, RobotError> {
    let name = shape.needed("filename")?;
    let scale = shape.numbers("scale")?.unwrap_or([1.0; 3]);
    if scale.contains(&0.0) {
        return Err(shape.bad("scale", shape.needed("scale")?));
    }
    for path in places(shape, name, folder)? {
        match folder.check(&path) {
            Ok(()) => return Ok(Some(Form::Mesh { path, scale })),
            Err(FolderError::Missing) => {}
            Err(why) => return Err(shape.refuse(Why::Named { path, why })),
        }
    }
    notes.tell(What::NoMesh { path: told(name) }, shape);
    Ok(None)
}

/// Where the mesh `name` may be, the likeliest first.
///
/// A package is a folder with its name. The folder that was picked holds it, or is it, maybe under another name.
fn places(shape: El<'_>, name: &str, folder: &dyn Folder) -> Result<Vec<FilePath>, RobotError> {
    if let Some(inside) = PACKAGES.iter().find_map(|start| name.strip_prefix(start)) {
        let whole = shape.path(inside)?;
        let Some((package, rest)) = whole.as_str().split_once('/') else {
            return Err(shape.bad("filename", name));
        };
        let rest = shape.path(rest)?;
        return Ok(if folder.name() == Some(package) {
            vec![rest, whole]
        } else {
            vec![whole, rest]
        });
    }
    // file:// is followed by an absolute path, and any other scheme names another PC
    if let Some((_, path)) = name.split_once("://") {
        return Err(shape.path(&format!("/{path}")).err().unwrap_or_else(|| shape.bad("filename", name)));
    }
    Ok(vec![shape.beside(shape.file(), name)?])
}

/// The part that an element such as `<parent>` in the joint names.
fn end(joint: El<'_>, tag: &'static str, names: &Names<'_>) -> Result<PartIndex, RobotError> {
    let link = joint.child(tag).ok_or_else(|| joint.refuse(Why::Missing { what: tag }))?;
    let part = link.needed("link")?;
    names.parts.get(part).copied().ok_or_else(|| link.bad("link", part))
}

fn joint(element: El<'_>, names: &Names<'_>, notes: &mut Notes) -> Result<Joint, RobotError> {
    const READ: [&str; 6] = ["origin", "parent", "child", "axis", "limit", "mimic"];
    for other in element.children().filter(|child| !READ.contains(&child.tag())) {
        notes.unread(other);
    }
    let kind = kind(element, notes)?;
    let joint = Joint::new(end(element, "parent", names)?, end(element, "child", names)?, kind);
    Ok(Joint {
        name: Some(element.needed("name")?.to_owned()),
        origin: origin(element)?,
        follows: follows(element, kind, names)?,
        ..joint
    })
}

fn kind(element: El<'_>, notes: &mut Notes) -> Result<Kind, RobotError> {
    match element.needed("type")? {
        "fixed" => Ok(Kind::Fixed),
        "revolute" => turning(element, notes),
        "continuous" => Ok(Kind::Continuous { axis: axis(element)?, most: turn_most(element)? }),
        "prismatic" => sliding(element, notes),
        "floating" => Ok(Kind::Free),
        "planar" => planar(element, notes),
        other => Err(element.bad("type", other)),
    }
}

fn planar(joint: El<'_>, notes: &mut Notes) -> Result<Kind, RobotError> {
    notes.tell(What::Planar { joint: told(joint.needed("name")?) }, joint);
    Ok(Kind::Free)
}

fn turning(joint: El<'_>, notes: &mut Notes) -> Result<Kind, RobotError> {
    let (axis, most) = (axis(joint)?, turn_most(joint)?);
    Ok(match range(joint, notes)? {
        Some([from, to]) => Kind::Turning { axis, range: Span { from: radians(from), to: radians(to) }, most },
        None => Kind::Continuous { axis, most },
    })
}

fn sliding(joint: El<'_>, notes: &mut Notes) -> Result<Kind, RobotError> {
    let range = range(joint, notes)?.map(|[from, to]| Span { from: metres(from), to: metres(to) });
    Ok(Kind::Sliding { axis: axis(joint)?, range, most: slide_most(joint)? })
}

/// The axis of a joint, X where the file does not say.
fn axis(joint: El<'_>) -> Result<Axis, RobotError> {
    let Some(axis) = joint.child("axis") else {
        return Ok(Axis::X);
    };
    let along = axis.numbers("xyz")?.ok_or_else(|| axis.refuse(Why::Missing { what: "xyz" }))?;
    Axis::new(along).ok_or_else(|| axis.bad("xyz", axis.attribute("xyz").unwrap_or_default()))
}

/// The least and the most value; `None`, which is noted, where there is no such pair. One that is left out is 0.
fn range(joint: El<'_>, notes: &mut Notes) -> Result<Option<[f64; 2]>, RobotError> {
    let bounds = match joint.child("limit") {
        Some(limit) => [limit.number("lower")?, limit.number("upper")?],
        None => [None, None],
    };
    let [from, to] = bounds.map(Option::unwrap_or_default);
    if bounds == [None, None] || from > to {
        notes.tell(What::NoLimits { joint: told(joint.needed("name")?) }, joint);
        return Ok(None);
    }
    Ok(Some([from, to]))
}

/// The most speed and effort.
fn most(joint: El<'_>) -> Result<[Option<f64>; 2], RobotError> {
    match joint.child("limit") {
        Some(limit) => Ok([limit.number("velocity")?, limit.number("effort")?]),
        None => Ok([None, None]),
    }
}

fn turn_most(joint: El<'_>) -> Result<TurnMost, RobotError> {
    let [speed, torque] = most(joint)?;
    Ok(TurnMost {
        speed: speed.and_then(quantity),
        torque: torque.and_then(quantity),
    })
}

fn slide_most(joint: El<'_>) -> Result<SlideMost, RobotError> {
    let [speed, force] = most(joint)?;
    Ok(SlideMost { speed: speed.and_then(quantity), force: force.and_then(quantity) })
}

/// The number in the unit asked for.
fn quantity<U>(number: f64) -> Option<Fixed<U, exact_units::prefix::One, f64>> {
    Fixed::try_new(number).ok()
}

fn follows(joint: El<'_>, kind: Kind, names: &Names<'_>) -> Result<Option<Follow>, RobotError> {
    let Some(mimic) = joint.child("mimic") else {
        return Ok(None);
    };
    let name = mimic.needed("joint")?;
    let leader = names.joints.get(name).copied().ok_or_else(|| mimic.bad("joint", name))?;
    let factor = mimic.number("multiplier")?.unwrap_or(1.0);
    let offset = mimic.number("offset")?.unwrap_or_default();
    // a joint that does not move follows nothing
    let zero = kind.zero();
    Ok(zero.map(|zero| Follow { leader, factor, offset: zero.with_number(offset) }))
}
