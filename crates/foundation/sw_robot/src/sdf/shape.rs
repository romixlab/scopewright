//! Shapes: the elements `<visual>` and `<collision>` of a link.

use super::frames::{Frames, To};
use super::pose;
use super::walk::{Thing, seen_from};
use crate::build::SHAPES_MAX;
use crate::error::{RobotError, Why};
use crate::folder::Folder;
use crate::notes::{Notes, What};
use crate::package::mesh_in;
use crate::place::{Axis, Place, Turn, from_z};
use crate::tree::{Form, Part, Role, Shape};
use crate::units::{Metres, metres};
use crate::xml::El;
use exact_units::Count;
use exact_units::units::Item;

/// Reads the shapes of links, and counts them.
pub(super) struct Shapes<'a> {
    pub(super) frames: &'a Frames<'a>,
    pub(super) folder: &'a dyn Folder,
    pub(super) count: Count<Item, u32>,
}

impl Shapes<'_> {
    /// The link with its shapes.
    pub(super) fn part(&mut self, link: &Thing<'_>, notes: &mut Notes) -> Result<Part, RobotError> {
        let mut shapes = Vec::new();
        for element in link.element.children() {
            let role = match element.tag() {
                "visual" => Role::Seen,
                "collision" => Role::Touched,
                "pose" => continue,
                _ => {
                    notes.unread(element);
                    continue;
                }
            };
            shapes.extend(self.shape(link, element, role, notes)?);
        }
        Ok(Part { name: Some(link.name.clone()), shapes })
    }

    /// One shape; `None` where it cannot be shown, which is noted.
    fn shape(&mut self, link: &Thing<'_>, element: El<'_>, role: Role, notes: &mut Notes) -> Result<Option<Shape>, RobotError> {
        self.count += Count::new(1);
        if self.count.get() > u32::from(SHAPES_MAX) {
            return Err(element.refuse(Why::TooMany { what: "shapes", most: SHAPES_MAX.into() }));
        }
        let place = self.place(link, element)?;
        let shape = geometry(element, notes)?;
        let (own, form) = match shape.tag() {
            // it says that there is no shape
            "empty" => return Ok(None),
            "plane" => plane(shape, role)?,
            "mesh" => (Turn::NONE, mesh(shape, self.folder, notes)?),
            _ => (Turn::NONE, simple(shape, notes)?),
        };
        let place = Place { turn: place.turn.then(own), ..place };
        Ok(form.map(|form| Shape { place, form, role }))
    }

    /// The place of a shape in the frame of its link.
    fn place(&self, link: &Thing<'_>, element: El<'_>) -> Result<Place, RobotError> {
        let said = pose::read(element)?;
        if said.seen_from.is_none() {
            return Ok(said.place);
        }
        let base = self.frames.resolve(element, link.scope, seen_from(&said, To::Frame(link.frame)))?;
        let from_link = self.frames.place(link.frame).back().then(self.frames.place(base));
        Ok(from_link.then(said.place))
    }
}

/// The element in the `<geometry>` of a visual or a collision. All else in them is told.
fn geometry<'a>(element: El<'a>, notes: &mut Notes) -> Result<El<'a>, RobotError> {
    let geometry = element.child("geometry").ok_or_else(|| element.refuse(Why::Missing { what: "geometry" }))?;
    let beside = element.children().filter(|child| !matches!(child.tag(), "pose" | "geometry"));
    for other in beside.chain(geometry.children().skip(1)) {
        notes.unread(other);
    }
    geometry.children().next().ok_or_else(|| geometry.refuse(Why::Missing { what: "a shape" }))
}

/// A shape said by its sizes; `None` for one that is not read, which is noted.
fn simple(shape: El<'_>, notes: &mut Notes) -> Result<Option<Form>, RobotError> {
    let form = match shape.tag() {
        "box" => Form::Box { sides: sizes(shape, "size")? },
        "ellipsoid" => Form::Ellipsoid { radii: sizes(shape, "radii")? },
        "sphere" | "cylinder" | "capsule" => round(shape)?,
        _ => {
            notes.unread(shape);
            return Ok(None);
        }
    };
    Ok(Some(form))
}

/// A shape with a radius, and with a length where it is no ball.
fn round(shape: El<'_>) -> Result<Form, RobotError> {
    let [radius] = sizes(shape, "radius")?;
    if shape.tag() == "sphere" {
        return Ok(Form::Sphere { radius });
    }
    let [length] = sizes(shape, "length")?;
    Ok(if shape.tag() == "capsule" {
        Form::Capsule { radius, length }
    } else {
        Form::Cylinder { radius, length }
    })
}

/// Lengths that have to be there and are not below 0.
fn sizes<const N: usize>(shape: El<'_>, tag: &'static str) -> Result<[Metres; N], RobotError> {
    let numbers = shape.said_numbers::<N>(tag)?.ok_or_else(|| shape.refuse(Why::Missing { what: tag }))?;
    if numbers.iter().any(|number| *number < 0.0) {
        return Err(shape.bad(tag, shape.needs_said(tag)?));
    }
    Ok(numbers.map(metres))
}

/// A plane and how it is turned. One that things touch has no end, whatever its size.
fn plane(shape: El<'_>, role: Role) -> Result<(Turn, Option<Form>), RobotError> {
    let normal = shape.said_numbers("normal")?.unwrap_or([0.0, 0.0, 1.0]);
    let normal = Axis::new(normal).ok_or_else(|| shape.bad("normal", shape.said("normal").ok().flatten().unwrap_or_default()))?;
    let sides = match role {
        Role::Touched => [None, None],
        _ if shape.child("size").is_none() => [Some(metres(1.0)); 2],
        _ => sizes(shape, "size")?.map(Some),
    };
    Ok((from_z(normal), Some(Form::Plane { sides })))
}

/// A mesh; `None` where it cannot be shown, which is noted.
fn mesh(shape: El<'_>, folder: &dyn Folder, notes: &mut Notes) -> Result<Option<Form>, RobotError> {
    let uri = shape.needs_said("uri")?;
    let scale = shape.said_numbers("scale")?.unwrap_or([1.0; 3]);
    if scale.contains(&0.0) {
        return Err(shape.bad("scale", shape.needs_said("scale")?));
    }
    if shape.child("submesh").is_some() {
        // the whole mesh in its place would show what the robot does not have there
        notes.tell(What::Setting { name: "a shape that is one part of a mesh" }, shape);
        return Ok(None);
    }
    mesh_in(folder, shape, ("uri", uri), notes).map(|path| path.map(|path| Form::Mesh { path, scale }))
}
