//! COLLADA (DAE): the triangles, their places, the colours, the unit and the up axis. The rest is left out.

mod faces;
mod tree;

use crate::builder::Builder;
use crate::place::{Transform, Vector, direction, scaled};
use crate::raw::number;
use crate::{Colour, Format, Limits, Mesh, MeshError, Metres, Note, Unit, UpAxis};
use faces::Faces;
use tree::{Node, Tree};

pub(crate) fn read(bytes: &[u8], limits: &Limits) -> Result<Mesh, MeshError> {
    let tree = Tree::new(bytes, limits)?;
    let root = tree
        .root()
        .filter(|root| tree.name(*root) == "COLLADA")
        .ok_or(MeshError::expected("a COLLADA file"))?;
    let (unit, up) = asset(&tree, root)?;
    let mut walk = Walk {
        faces: Faces::new(&tree, limits),
        builder: Builder::new(*limits, Some(unit), Some(up)),
        tree: &tree,
        limits,
    };
    walk.scene(root)?;
    walk.builder.finish(Format::Collada)
}

/// The unit and the up axis. The standard says a metre and Y for a file that leaves them out.
fn asset(tree: &Tree<'_>, root: Node) -> Result<(Unit, UpAxis), MeshError> {
    let mut unit = Unit::METRE;
    let mut up = UpAxis::Y;
    let Some(asset) = tree.child(root, "asset") else {
        return Ok((unit, up));
    };
    if let Some(node) = tree.child(asset, "unit")
        && let Some(text) = tree.attribute(node, "meter")?
    {
        let length = number(text.trim()).and_then(|metres| Unit::new(Metres::of(metres)));
        unit = length.ok_or_else(|| tree.expected(node, "a length in metres"))?;
    }
    if let Some(node) = tree.child(asset, "up_axis") {
        up = match tree.words(node)?.next() {
            Some("X_UP") => UpAxis::X,
            Some("Y_UP") => UpAxis::Y,
            Some("Z_UP") => UpAxis::Z,
            _ => return Err(tree.expected(node, "an up axis")),
        };
    }
    Ok((unit, up))
}

/// A walk through the nodes of the scene.
struct Walk<'t, 'x> {
    tree: &'t Tree<'x>,
    limits: &'t Limits,
    faces: Faces<'t, 'x>,
    builder: Builder,
}

/// A node still to be visited: which, where its parent put it, and how deep it lies.
struct Visit {
    node: Node,
    parent: Transform,
    depth: u32,
}

/// Most nodes that are visited: a node may be held by many others.
const VISITS_MAX: usize = 1 << 16;

impl Walk<'_, '_> {
    fn scene(&mut self, root: Node) -> Result<(), MeshError> {
        let tree = self.tree;
        let shown = tree.down(root, &["scene", "instance_visual_scene"]);
        let scene = match shown {
            Some(shown) => tree.named(shown, "url", "the scene to show")?,
            None => tree
                .down(root, &["library_visual_scenes", "visual_scene"])
                .ok_or(MeshError::Empty(Format::Collada))?,
        };
        let mut left = Vec::new();
        let mut seen = 0;
        self.inside(scene, (&Transform::NONE, 1), &mut left)?;
        while let Some(Visit { node, parent, depth }) = left.pop() {
            seen += 1;
            if seen > VISITS_MAX {
                return Err(MeshError::TooMany { what: "nodes", most: VISITS_MAX as u32 });
            }
            let most = self.limits.depth_max.get();
            if depth > most {
                return Err(MeshError::TooMany { what: "nodes inside of each other", most });
            }
            let place = parent.after(&self.transform(node)?);
            self.inside(node, (&place, depth + 1), &mut left)?;
        }
        Ok(())
    }

    /// Adds the shapes in a node or a scene, and puts its nodes to those `left`.
    fn inside(&mut self, holder: Node, (place, depth): (&Transform, u32), left: &mut Vec<Visit>) -> Result<(), MeshError> {
        let tree = self.tree;
        let from = left.len();
        for child in tree.children(holder) {
            match tree.name(child) {
                "node" => left.push(Visit { node: child, parent: *place, depth }),
                "instance_node" => left.push(Visit { node: tree.named(child, "url", "a node")?, parent: *place, depth }),
                "instance_geometry" | "instance_controller" => self.shown((holder, child), place)?,
                _ => {}
            }
        }
        if left.len() > VISITS_MAX {
            return Err(MeshError::TooMany { what: "nodes", most: VISITS_MAX as u32 });
        }
        tree.check()?;
        // the last one is taken first
        if let Some(added) = left.get_mut(from..) {
            added.reverse();
        }
        Ok(())
    }

    /// Adds the shape that `instance` shows.
    fn shown(&mut self, (holder, instance): (Node, Node), place: &Transform) -> Result<(), MeshError> {
        self.tree.check()?;
        if self.tree.name(instance) == "instance_controller" {
            return self.controller((holder, instance), place);
        }
        let geometry = self.tree.named(instance, "url", "a geometry")?;
        self.geometry((holder, instance, geometry), place)
    }

    /// A shape that bends or melts into others, as it is at rest.
    fn controller(&mut self, (holder, instance): (Node, Node), place: &Transform) -> Result<(), MeshError> {
        let tree = self.tree;
        let controller = tree.named(instance, "url", "a controller")?;
        self.builder.note(Note::AtRest);
        let missing = MeshError::missing("the shape of a controller");
        let kind = tree.child(controller, "skin").or_else(|| tree.child(controller, "morph")).ok_or(missing)?;
        let shape = tree.named(kind, "source", "the shape of a controller")?;
        let bound = match tree.child(kind, "bind_shape_matrix") {
            Some(node) => place.after(&self.matrix(node)?),
            None => *place,
        };
        self.geometry((holder, instance, shape), &bound)
    }

    /// Adds the triangles of a geometry that the node `holder` shows by `instance`.
    fn geometry(&mut self, (holder, instance, geometry): (Node, Node, Node), place: &Transform) -> Result<(), MeshError> {
        let tree = self.tree;
        let Some(mesh) = tree.child(geometry, "mesh").or_else(|| tree.child(geometry, "convex_mesh")) else {
            if tree.child(geometry, "spline").is_some() {
                self.builder.note(Note::PointsAndLines);
                return Ok(());
            }
            return Err(MeshError::missing("the mesh of a geometry"));
        };
        let own = tree.attribute(holder, "name")?.filter(|name| !name.is_empty());
        let name = own.or(tree.attribute(geometry, "name")?).unwrap_or_default();
        for primitive in tree.children(mesh) {
            match tree.name(primitive) {
                "triangles" | "polylist" | "polygons" | "tristrips" | "trifans" => {
                    let colour = self.colour(instance, primitive)?;
                    self.builder.part(&name, colour)?;
                    self.faces.add(mesh, primitive, place, &mut self.builder)?;
                }
                "lines" | "linestrips" => self.builder.note(Note::PointsAndLines),
                _ => {}
            }
        }
        tree.check()
    }

    /// The colour of the material that `instance` gives the triangles of `primitive`.
    fn colour(&mut self, instance: Node, primitive: Node) -> Result<Option<Colour>, MeshError> {
        let tree = self.tree;
        let Some(symbol) = tree.attribute(primitive, "material")? else {
            return Ok(None);
        };
        let mut material = None;
        if let Some(bound) = tree.down(instance, &["bind_material", "technique_common"]) {
            for one in tree.children(bound) {
                if tree.attribute(one, "symbol")?.is_some_and(|text| text == symbol) {
                    material = tree.attribute(one, "target")?.and_then(|target| tree.by_id(&target));
                    break;
                }
            }
        }
        // some programs bind nothing, and mean the material of that name
        let Some(material) = material.or_else(|| tree.by_id(&symbol)) else {
            self.builder.note(Note::NoMaterial(crate::error::shown(&symbol)));
            return Ok(None);
        };
        let Some(effect) = tree.child(material, "instance_effect") else {
            return Ok(None);
        };
        let effect = tree.named(effect, "url", "an effect")?;
        let Some(technique) = tree.down(effect, &["profile_COMMON", "technique"]) else {
            return Ok(None);
        };
        let is_shading = |node: &Node| ["phong", "lambert", "blinn", "constant"].contains(&tree.name(*node));
        let Some(shading) = tree.children(technique).find(is_shading) else {
            return Ok(None);
        };
        let diffuse = tree.child(shading, "diffuse").or_else(|| tree.child(shading, "emission"));
        let Some(diffuse) = diffuse else { return Ok(None) };
        let Some(colour) = tree.child(diffuse, "color") else {
            if tree.child(diffuse, "texture").is_some() {
                self.builder.note(Note::Pictures);
            }
            return Ok(None);
        };
        let [r, g, b, _] = self.numbers::<4>(colour)?;
        // programs do not agree which way round its fourth number is
        Ok(Some(Colour::of_parts([r, g, b, 1.0])))
    }

    /// Where a node puts what it holds: its moves, turns and scales, the last one first.
    fn transform(&self, node: Node) -> Result<Transform, MeshError> {
        let mut whole = Transform::NONE;
        for child in self.tree.children(node) {
            if let Some(one) = self.step(child)? {
                whole = whole.after(&one);
            }
        }
        Ok(whole)
    }

    /// One move, turn or scale; none for what is no such thing.
    fn step(&self, node: Node) -> Result<Option<Transform>, MeshError> {
        const STRAIGHT: [f64; 4] = [0.0, 0.0, 0.0, 1.0];
        Ok(Some(match self.tree.name(node) {
            "matrix" => self.matrix(node)?,
            "translate" => parts(self.numbers(node)?, STRAIGHT, [1.0; 3]),
            "scale" => parts([0.0; 3], STRAIGHT, self.numbers(node)?),
            "rotate" => {
                let [x, y, z, by] = self.numbers(node)?;
                turn([x, y, z], by.to_radians())
            }
            name @ ("skew" | "lookat") => return Err(MeshError::Unsupported(format!("the transform {name} of COLLADA"))),
            _ => return Ok(None),
        }))
    }

    /// A matrix, row after row.
    fn matrix(&self, node: Node) -> Result<Transform, MeshError> {
        let [ax, bx, cx, tx, ay, by, cy, ty, az, bz, cz, tz, ..] = self.numbers::<16>(node)?;
        Ok(Transform::of_axes([ax, ay, az], [bx, by, bz], [cx, cy, cz], [tx, ty, tz]))
    }

    /// Exactly so many numbers.
    fn numbers<const LEN: usize>(&self, node: Node) -> Result<[f64; LEN], MeshError> {
        let expected = || self.tree.expected(node, "another count of numbers");
        let mut words = self.tree.words(node)?;
        let mut numbers = [0.0; LEN];
        for place in &mut numbers {
            *place = words.next().and_then(number).ok_or_else(expected)?;
        }
        if words.next().is_some() { Err(expected()) } else { Ok(numbers) }
    }
}

/// A move, a turn and a scale in one; a turn without a length is none.
fn parts(moved: Vector, turned: [f64; 4], scale: Vector) -> Transform {
    Transform::of_parts(moved, turned, scale).unwrap_or(Transform::NONE)
}

/// A turn about an axis by the right hand, by so many radians.
fn turn(axis: Vector, by: f64) -> Transform {
    let Some(axis) = direction(axis) else { return Transform::NONE };
    let (sin, cos) = libm::sincos(by / 2.0);
    let [x, y, z] = scaled(axis, sin);
    parts([0.0; 3], [x, y, z, cos], [1.0; 3])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_goes_by_the_right_hand() {
        let [x, y, z] = turn([0.0, 0.0, 2.0], core::f64::consts::FRAC_PI_2).place([1.0, 0.0, 5.0]);
        assert!(x.abs() < 1e-12 && (y - 1.0).abs() < 1e-12 && (z - 5.0).abs() < 1e-12, "{x} {y} {z}");
        assert_eq!(turn([0.0; 3], 1.0), Transform::NONE);
    }
}
