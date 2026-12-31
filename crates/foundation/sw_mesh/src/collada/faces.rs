//! The faces of a COLLADA mesh: triangles, polygons, strips and fans, over shared lists of numbers.

use super::tree::{Node, Tree};
use crate::builder::{Builder, fan};
use crate::mesh::placed;
use crate::place::{Transform, Vector};
use crate::raw::number;
use crate::{Limits, MeshError, Note};
use std::collections::HashMap;
use std::rc::Rc;

/// Most numbers that belong to one corner of a face.
const STRIDE_MAX: u32 = 32;

/// A list of places or directions.
type Vectors = Rc<Vec<Vector>>;

/// Which place and which normal a corner of a face has.
type Corner = (u32, Option<u32>);

/// Reads faces. Each list of numbers is read once, and the lists share a limit.
pub(super) struct Faces<'t, 'x> {
    tree: &'t Tree<'x>,
    corners_max: u32,
    lists: HashMap<Node, Vectors>,
    left: u32,
    vectors_max: u32,
}

/// Where the numbers of a primitive are.
struct Inputs {
    places: Vectors,
    normals: Option<Vectors>,
    /// Which of the numbers of a corner names its place.
    place: u32,
    /// Which names its normal.
    normal: u32,
    /// How many numbers a corner has.
    stride: u32,
}

impl<'t, 'x> Faces<'t, 'x> {
    pub(super) fn new(tree: &'t Tree<'x>, limits: &Limits) -> Self {
        // places and normals
        let vectors_max = limits.vertices_max.get().saturating_mul(2);
        Self {
            tree,
            // a face of n corners has n - 2 triangles
            corners_max: limits.triangles_max.get().saturating_mul(3).saturating_add(2),
            lists: HashMap::new(),
            left: vectors_max,
            vectors_max,
        }
    }

    /// Adds the triangles of `primitive`, one of the elements of `mesh`.
    pub(super) fn add(&mut self, mesh: Node, primitive: Node, place: &Transform, builder: &mut Builder) -> Result<(), MeshError> {
        let tree = self.tree;
        let inputs = self.inputs(mesh, primitive)?;
        let mut shape = Shape { inputs: &inputs, place, known: HashMap::new(), builder };
        let mut left = self.corners_max;
        for child in tree.children(primitive) {
            let list = match tree.name(child) {
                "p" => Some(child),
                "ph" => {
                    // the hole is left out, and so filled
                    shape.builder.note(Note::Dented);
                    tree.child(child, "p")
                }
                _ => None,
            };
            if let Some(list) = list {
                let corners = self.corners(list, &inputs, &mut left)?;
                self.faces((primitive, list), &corners, &mut shape)?;
            }
        }
        tree.check()
    }

    /// Adds the faces that `primitive` makes of the corners in one `list`.
    fn faces(&self, (primitive, list): (Node, Node), corners: &[Corner], shape: &mut Shape<'_>) -> Result<(), MeshError> {
        match self.tree.name(primitive) {
            "triangles" => {
                let (triangles, rest) = corners.as_chunks::<3>();
                if !rest.is_empty() {
                    return Err(self.tree.expected(list, "three corners for each triangle"));
                }
                triangles.iter().try_for_each(|triangle| shape.triangle(*triangle))
            }
            "polylist" => self.polygons(primitive, corners, shape),
            "tristrips" => shape.strip(corners),
            "trifans" => shape.fan(corners),
            _ => shape.polygon(corners),
        }
    }

    /// Cuts the corners of a `polylist` into its polygons.
    fn polygons(&self, primitive: Node, corners: &[Corner], shape: &mut Shape<'_>) -> Result<(), MeshError> {
        let counts = self.tree.child(primitive, "vcount").ok_or_else(|| self.tree.expected(primitive, "a vcount"))?;
        let mut rest = corners;
        for word in self.tree.words(counts)? {
            let many = word.parse::<usize>().ok().ok_or_else(|| self.tree.expected(counts, "a whole number"))?;
            // each count takes a corner at least, so that the counts end with the corners
            let cut = rest.split_at_checked(many).filter(|_| many > 0);
            let (polygon, after) = cut.ok_or(MeshError::Cut("a polygon"))?;
            shape.polygon(polygon)?;
            rest = after;
        }
        if rest.is_empty() {
            Ok(())
        } else {
            Err(self.tree.expected(counts, "the corners of every polygon"))
        }
    }

    /// The corners in a list of indices.
    fn corners(&self, list: Node, inputs: &Inputs, left: &mut u32) -> Result<Vec<Corner>, MeshError> {
        let mut corners = Vec::new();
        let mut words = self.tree.words(list)?.peekable();
        while words.peek().is_some() {
            *left = left
                .checked_sub(1)
                .ok_or(MeshError::TooMany { what: "corners of triangles", most: self.corners_max })?;
            let mut corner = [0; STRIDE_MAX as usize];
            for index in corner.iter_mut().take(inputs.stride as usize) {
                let word = words.next().ok_or(MeshError::Cut("a corner of a face"))?;
                *index = word.parse().ok().ok_or_else(|| self.tree.expected(list, "a whole number"))?;
            }
            let index = |place: u32| corner.get(place as usize).copied().unwrap_or_default();
            corners.push((index(inputs.place), inputs.normals.as_ref().map(|_| index(inputs.normal))));
        }
        Ok(corners)
    }

    fn inputs(&mut self, mesh: Node, primitive: Node) -> Result<Inputs, MeshError> {
        let tree = self.tree;
        let own = self.named_inputs(primitive)?;
        let stride = own.iter().map(|input| input.offset + 1).max().unwrap_or(1);
        let place = find(&own, "VERTEX").ok_or_else(|| tree.expected(primitive, "an input of corners"))?.offset;
        let vertices = tree.child(mesh, "vertices").ok_or(MeshError::missing("the corners of a mesh"))?;
        let shared = self.named_inputs(vertices)?;
        let places = find(&shared, "POSITION").ok_or_else(|| tree.expected(vertices, "an input of places"))?;
        // normals of the corners go by the number of the corner
        let normals = find(&own, "NORMAL").map(|input| (input.node, input.offset));
        let normals = normals.or_else(|| find(&shared, "NORMAL").map(|input| (input.node, place)));
        Ok(Inputs {
            places: self.source(places.node)?,
            normals: normals.map(|(node, _)| self.source(node)).transpose()?,
            place,
            normal: normals.map_or(place, |(_, offset)| offset),
            stride,
        })
    }

    /// The inputs that stand in `holder`.
    fn named_inputs(&self, holder: Node) -> Result<Vec<Input>, MeshError> {
        let tree = self.tree;
        let mut inputs = Vec::new();
        for node in tree.children(holder).filter(|child| tree.name(*child) == "input") {
            let offset = tree.whole(node, "offset", 0)?;
            if offset >= STRIDE_MAX || inputs.len() >= STRIDE_MAX as usize {
                return Err(MeshError::TooMany { what: "numbers for a corner", most: STRIDE_MAX });
            }
            let semantic = tree.attribute(node, "semantic")?.unwrap_or_default().into_owned();
            inputs.push(Input { node, semantic, offset });
        }
        Ok(inputs)
    }

    /// The list that an input names.
    fn source(&mut self, input: Node) -> Result<Vectors, MeshError> {
        let source = self.tree.named(input, "source", "a list of numbers")?;
        if let Some(list) = self.lists.get(&source) {
            return Ok(Rc::clone(list));
        }
        let list = Rc::new(self.vectors(source)?);
        self.lists.insert(source, Rc::clone(&list));
        Ok(list)
    }

    /// How the numbers of a source are laid out, and the element that holds them.
    fn array(&self, source: Node) -> Result<(Node, Node), MeshError> {
        let tree = self.tree;
        let accessor = tree.down(source, &["technique_common", "accessor"]);
        let accessor = accessor.ok_or_else(|| tree.expected(source, "a list of numbers"))?;
        let inside = tree.child(source, "float_array");
        let array = inside.map_or_else(|| tree.named(accessor, "source", "a list of numbers"), Ok)?;
        Ok((accessor, array))
    }

    /// Reads a list of numbers, three for each place and what else stands between them.
    fn vectors(&mut self, source: Node) -> Result<Vec<Vector>, MeshError> {
        let tree = self.tree;
        let (accessor, array) = self.array(source)?;
        let stride = tree.whole(accessor, "stride", 1)?;
        if !(3..=STRIDE_MAX).contains(&stride) {
            return Err(tree.expected(accessor, "three numbers for each place"));
        }
        let mut words = tree.words(array)?.skip(tree.whole(accessor, "offset", 0)? as usize);
        let many = tree.whole(accessor, "count", 0)?;
        self.left = self.left.checked_sub(many).ok_or(MeshError::TooMany { what: "corners", most: self.vectors_max })?;
        // the memory grows with the numbers that are there, not with the count
        let mut vectors = Vec::new();
        for _ in 0..many {
            vectors.push(vector(&mut words, || tree.expected(array, "a number"))?);
            words.by_ref().take(stride as usize - 3).for_each(drop);
        }
        Ok(vectors)
    }
}

/// The next three of `words`, which must be numbers.
fn vector<'w>(words: &mut impl Iterator<Item = &'w str>, no_number: impl Fn() -> MeshError) -> Result<Vector, MeshError> {
    let mut vector = [0.0; 3];
    for place in &mut vector {
        let word = words.next().ok_or(MeshError::Cut("a list of numbers"))?;
        *place = number(word).ok_or_else(&no_number)?;
    }
    Ok(vector)
}

/// The first input that says this.
fn find<'i>(inputs: &'i [Input], semantic: &str) -> Option<&'i Input> {
    inputs.iter().find(|input| input.semantic == semantic)
}

/// An `input`: which numbers of a corner say what.
struct Input {
    node: Node,
    semantic: String,
    offset: u32,
}

/// Puts the faces of one primitive into the mesh.
struct Shape<'s> {
    inputs: &'s Inputs,
    place: &'s Transform,
    /// The corners that are in the mesh already.
    known: HashMap<Corner, u32>,
    builder: &'s mut Builder,
}

impl Shape<'_> {
    fn at(&self, (place, _): Corner) -> Result<Vector, MeshError> {
        self.inputs.places.get(place as usize).copied().ok_or(MeshError::missing("the corner of a face"))
    }

    fn triangle(&mut self, corners: [Corner; 3]) -> Result<(), MeshError> {
        let [a, b, c] = corners;
        if self.inputs.normals.is_none() {
            let corners = [self.at(a)?, self.at(b)?, self.at(c)?];
            return self.builder.flat(placed(corners, self.place));
        }
        let [a, b, c] = [self.shared(a)?, self.shared(b)?, self.shared(c)?];
        self.builder.triangle(if self.place.is_mirror() { [a, c, b] } else { [a, b, c] })
    }

    /// The corner in the mesh, with the normal that the file gives it.
    fn shared(&mut self, corner: Corner) -> Result<u32, MeshError> {
        if let Some(vertex) = self.known.get(&corner) {
            return Ok(*vertex);
        }
        let normals = self.inputs.normals.as_deref();
        let normal = corner
            .1
            .and_then(|normal| normals?.get(normal as usize))
            .ok_or(MeshError::missing("the normal of a face"))?;
        let vertex = self.builder.vertex(self.place.place(self.at(corner)?), Some(self.place.normal(*normal)))?;
        self.known.insert(corner, vertex);
        Ok(vertex)
    }

    fn strip(&mut self, corners: &[Corner]) -> Result<(), MeshError> {
        for (k, triangle) in corners.windows(3).enumerate() {
            if let [a, b, c] = triangle {
                self.triangle(if k % 2 == 1 { [*a, *c, *b] } else { [*a, *b, *c] })?;
            }
        }
        Ok(())
    }

    fn fan(&mut self, corners: &[Corner]) -> Result<(), MeshError> {
        let Some((first, rest)) = corners.split_first() else {
            return Ok(());
        };
        for edge in rest.windows(2) {
            if let [b, c] = edge {
                self.triangle([*first, *b, *c])?;
            }
        }
        Ok(())
    }

    fn polygon(&mut self, corners: &[Corner]) -> Result<(), MeshError> {
        if let [a, b, c] = corners {
            return self.triangle([*a, *b, *c]);
        }
        let places = corners.iter().map(|corner| self.at(*corner)).collect::<Result<Vec<_>, _>>()?;
        let mut triangles = Vec::new();
        if !fan(&places, &mut triangles) {
            self.builder.note(Note::Dented);
        }
        for [a, b, c] in triangles {
            if let (Some(a), Some(b), Some(c)) = (corners.get(a), corners.get(b), corners.get(c)) {
                self.triangle([*a, *b, *c])?;
            }
        }
        Ok(())
    }
}
