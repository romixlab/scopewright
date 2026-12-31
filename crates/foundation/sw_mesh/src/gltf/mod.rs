//! glTF 2.0, as text and packed into one file (GLB). Metres, Y up.
//!
//! The reader is this crate's own and takes only what makes a shape: the `gltf` crate panics on some damaged files.

mod buffers;
mod json;

use crate::builder::Builder;
use crate::error::shown;
use crate::format::GLB_MAGIC;
use crate::mesh::placed;
use crate::place::Transform;
use crate::raw::u32_at;
use crate::{Colour, Folder, Format, Limits, Mesh, MeshError, Note, Unit, UpAxis};
use buffers::Buffers;
use json::{Node, Primitive, Root};
use std::collections::{BTreeSet, HashMap};

/// The bytes before the first chunk of a GLB file.
const HEAD_LEN: usize = 12;
/// The kind of a chunk that holds JSON.
const JSON: u32 = u32::from_le_bytes(*b"JSON");
/// The kind of a chunk that holds the first buffer.
const BIN: u32 = u32::from_le_bytes(*b"BIN\0");
/// Most nodes that are visited: a node may be reached by many ways.
const VISITS_MAX: usize = 1 << 16;

pub(crate) fn read(bytes: &[u8], folder: &dyn Folder, limits: &Limits) -> Result<Mesh, MeshError> {
    let (json, packed) = if bytes.starts_with(GLB_MAGIC) {
        unpack(bytes)?
    } else {
        (bytes, None)
    };
    let json = json.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(json);
    let root: Root = serde_json::from_slice(json).map_err(MeshError::Json)?;
    if !root.asset.version.starts_with("2.") {
        return Err(MeshError::Unsupported(format!("glTF {}", shown(&root.asset.version))));
    }
    if let Some(needed) = root.extensions_required.0.iter().find(|name| !is_known(name)) {
        return Err(MeshError::Unsupported(shown(needed)));
    }
    let mut walk = Walk {
        root: &root,
        buffers: Buffers::new(&root, packed, bytes.len(), (folder, limits))?,
        limits,
        builder: Builder::new(*limits, Some(Unit::METRE), Some(UpAxis::Y)),
    };
    if !root.animations.0.is_empty() {
        walk.builder.note(Note::AtRest);
    }
    walk.nodes()?;
    walk.builder.finish(Format::Gltf)
}

/// Whether a file that needs this extension still has the right shape without it.
fn is_known(extension: &str) -> bool {
    let looks = ["KHR_materials_", "KHR_texture_", "EXT_texture_", "KHR_lights_", "EXT_lights_"];
    extension == "KHR_mesh_quantization" || looks.iter().any(|start| extension.starts_with(start))
}

/// The JSON and the first buffer of a GLB file.
fn unpack(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), MeshError> {
    let cut = || MeshError::Cut("a chunk");
    let field = |at| u32_at(bytes, at).ok_or_else(cut);
    let version = field(4)?;
    if version != 2 {
        return Err(MeshError::Unsupported(format!("version {version} of GLB")));
    }
    let end = field(8)? as usize;
    let rest = bytes.get(HEAD_LEN..end).ok_or_else(cut)?;
    let (kind, json, mut rest) = chunk(rest)?;
    if kind != JSON {
        return Err(MeshError::expected("a chunk of JSON"));
    }
    while !rest.is_empty() {
        let (kind, held, after) = chunk(rest)?;
        if kind == BIN {
            return Ok((json, Some(held)));
        }
        rest = after;
    }
    Ok((json, None))
}

/// The first chunk of `bytes`: its kind, what it holds, and what comes after it.
fn chunk(bytes: &[u8]) -> Result<(u32, &[u8], &[u8]), MeshError> {
    let cut = || MeshError::Cut("a chunk");
    let (len, kind) = u32_at(bytes, 0).zip(u32_at(bytes, 4)).ok_or_else(cut)?;
    let (held, after) = bytes.get(8..).and_then(|rest| rest.split_at_checked(len as usize)).ok_or_else(cut)?;
    Ok((kind, held, after))
}

/// A walk through the nodes of the scene.
struct Walk<'r> {
    root: &'r Root,
    buffers: Buffers<'r>,
    limits: &'r Limits,
    builder: Builder,
}

/// A node still to be visited: which, where its parent put it, and how deep it lies.
struct Visit {
    node: u32,
    parent: Transform,
    depth: u32,
}

impl Walk<'_> {
    /// The nodes that no other holds, of the scene that is shown first.
    fn tops(&self) -> Result<Vec<u32>, MeshError> {
        let scene = self.root.scene.unwrap_or(0) as usize;
        match self.root.scenes.0.get(scene) {
            Some(scene) => Ok(scene.nodes.0.clone()),
            None if self.root.scene.is_some() => Err(MeshError::missing("the scene to show")),
            None => {
                let held: BTreeSet<u32> = self.root.nodes.0.iter().flat_map(|node| node.children.0.iter().copied()).collect();
                Ok((0..self.root.nodes.0.len() as u32).filter(|node| !held.contains(node)).collect())
            }
        }
    }

    fn nodes(&mut self) -> Result<(), MeshError> {
        let first = |node: &u32| Visit { node: *node, parent: Transform::NONE, depth: 1 };
        let mut left: Vec<Visit> = self.tops()?.iter().rev().map(first).collect();
        let mut seen = left.len();
        while let Some(Visit { node, parent, depth }) = left.pop() {
            let root = self.root;
            let node = root.nodes.0.get(node as usize).ok_or(MeshError::missing("a node"))?;
            let most = self.limits.depth_max.get();
            if depth > most {
                return Err(MeshError::TooMany { what: "nodes inside of each other", most });
            }
            seen += node.children.0.len();
            if seen > VISITS_MAX {
                return Err(MeshError::TooMany { what: "nodes", most: VISITS_MAX as u32 });
            }
            let place = parent.after(&transform(node)?);
            let child = |node: &u32| Visit { node: *node, parent: place, depth: depth + 1 };
            left.extend(node.children.0.iter().rev().map(child));
            self.node(node, &place)?;
        }
        Ok(())
    }

    fn node(&mut self, node: &Node, place: &Transform) -> Result<(), MeshError> {
        let Some(mesh) = node.mesh else { return Ok(()) };
        let root = self.root;
        let mesh = root.meshes.0.get(mesh as usize).ok_or(MeshError::missing("a mesh"))?;
        if node.skin.is_some() {
            self.builder.note(Note::AtRest);
        }
        let name = if node.name.is_empty() { &mesh.name } else { &node.name };
        for primitive in &mesh.primitives.0 {
            let colour = self.colour(primitive)?;
            self.builder.part(name, colour)?;
            self.primitive(primitive, place)?;
        }
        Ok(())
    }

    /// The colour of a primitive's material.
    fn colour(&mut self, primitive: &Primitive) -> Result<Option<Colour>, MeshError> {
        if primitive.attributes.colour.is_some() {
            self.builder.note(Note::FineColours);
        }
        let Some(material) = primitive.material else { return Ok(None) };
        let material = self.root.materials.0.get(material as usize).ok_or(MeshError::missing("a material"))?;
        let surface = &material.pbr_metallic_roughness;
        if surface.base_color_texture.is_some() {
            self.builder.note(Note::Pictures);
        }
        Ok(Some(Colour::of_linear(surface.base_color_factor)))
    }

    fn primitive(&mut self, primitive: &Primitive, place: &Transform) -> Result<(), MeshError> {
        if primitive.mode < 4 {
            self.builder.note(Note::PointsAndLines);
            return Ok(());
        }
        if !primitive.targets.0.is_empty() {
            self.builder.note(Note::AtRest);
        }
        let corners = self.corners(primitive)?;
        let triangles = triangles(primitive.mode, &corners)?;
        self.builder.room_for(triangles.len() as u64)?;
        let position = primitive.attributes.position.ok_or(MeshError::missing("the corners of a primitive"))?;
        match primitive.attributes.normal {
            Some(normal) => self.smooth((position, normal), &triangles, place),
            None => self.flat(position, &triangles, place),
        }
    }

    /// The corners of a primitive in the order of its triangles.
    fn corners(&mut self, primitive: &Primitive) -> Result<Vec<u32>, MeshError> {
        // so many corners make too many triangles in every mode
        let most = self.limits.triangles_max.get().saturating_mul(3).saturating_add(2);
        let within = |len: u32| {
            if len > most {
                Err(MeshError::TooMany { what: "corners of triangles", most })
            } else {
                Ok(len)
            }
        };
        if let Some(indices) = primitive.indices {
            let indices = self.buffers.numbers::<1>(indices, "SCALAR")?;
            return (0..within(indices.len())?).map(|k| indices.get(k).map(|[corner]| corner as u32)).collect();
        }
        let position = primitive.attributes.position.ok_or(MeshError::missing("the corners of a primitive"))?;
        Ok((0..within(self.buffers.numbers::<3>(position, "VEC3")?.len())?).collect())
    }

    /// Adds triangles that share corners, with the normals of the file.
    fn smooth(&mut self, (position, normal): (u32, u32), triangles: &[[u32; 3]], place: &Transform) -> Result<(), MeshError> {
        let mut known: HashMap<u32, u32> = HashMap::new();
        let mut used: Vec<u32> = triangles.iter().flatten().copied().collect();
        used.sort_unstable();
        used.dedup();
        let places = self.buffers.numbers::<3>(position, "VEC3")?;
        let places: Vec<_> = used.iter().map(|corner| places.get(*corner)).collect::<Result<_, _>>()?;
        let normals = self.buffers.numbers::<3>(normal, "VEC3")?;
        for (corner, at) in used.iter().zip(places) {
            let vertex = self.builder.vertex(place.place(at), Some(place.normal(normals.get(*corner)?)))?;
            known.insert(*corner, vertex);
        }
        for triangle in triangles {
            let triangle = if place.is_mirror() { swapped(*triangle) } else { *triangle };
            self.builder.triangle(triangle.map(|corner| known.get(&corner).copied().unwrap_or(u32::MAX)))?;
        }
        Ok(())
    }

    /// Adds triangles without normals, which then are flat, as glTF says.
    fn flat(&mut self, position: u32, triangles: &[[u32; 3]], place: &Transform) -> Result<(), MeshError> {
        let places = self.buffers.numbers::<3>(position, "VEC3")?;
        for [a, b, c] in triangles {
            let corners = [places.get(*a)?, places.get(*b)?, places.get(*c)?];
            self.builder.flat(placed(corners, place))?;
        }
        Ok(())
    }
}

const fn swapped([a, b, c]: [u32; 3]) -> [u32; 3] {
    [a, c, b]
}

/// The triangles of `corners` in a mode of glTF: separate, a strip, or a fan.
fn triangles(mode: u32, corners: &[u32]) -> Result<Vec<[u32; 3]>, MeshError> {
    let three = |corners: &[u32]| corners.first_chunk().copied();
    Ok(match mode {
        4 if corners.len().is_multiple_of(3) => corners.as_chunks::<3>().0.to_vec(),
        4 => return Err(MeshError::expected("three corners for each triangle")),
        5 => {
            let strip = corners.windows(3).filter_map(three).enumerate();
            strip.map(|(k, triangle)| if k % 2 == 1 { swapped(triangle) } else { triangle }).collect()
        }
        6 => {
            let (first, rest) = corners.split_first().unwrap_or((&0, &[]));
            rest.windows(2).filter_map(|edge| Some([*first, *edge.first()?, *edge.last()?])).collect()
        }
        _ => return Err(MeshError::expected("a mode of glTF")),
    })
}

/// Where a node puts what it holds.
fn transform(node: &Node) -> Result<Transform, MeshError> {
    if let Some([ax, ay, az, _, bx, by, bz, _, cx, cy, cz, _, tx, ty, tz, _]) = node.matrix {
        return Ok(Transform::of_axes([ax, ay, az], [bx, by, bz], [cx, cy, cz], [tx, ty, tz]));
    }
    Transform::of_parts(node.translation, node.rotation, node.scale).ok_or(MeshError::expected("a turn of a node"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_and_fans_keep_their_outside() {
        assert_eq!(triangles(5, &[0, 1, 2, 3]).expect("a strip"), [[0, 1, 2], [1, 3, 2]]);
        assert_eq!(triangles(6, &[0, 1, 2, 3]).expect("a fan"), [[0, 1, 2], [0, 2, 3]]);
        assert_eq!(triangles(4, &[2, 1, 0]).expect("triangles"), [[2, 1, 0]]);
        assert!(triangles(4, &[0, 1]).is_err());
        assert!(triangles(9, &[0, 1, 2]).is_err());
        for mode in [5, 6] {
            assert_eq!(triangles(mode, &[]).expect("none").len(), 0);
        }
    }

    #[test]
    fn an_extension_that_packs_the_shape_is_refused() {
        assert!(!is_known("KHR_draco_mesh_compression"));
        assert!(!is_known("EXT_meshopt_compression"));
        assert!(is_known("KHR_materials_unlit"));
        assert!(is_known("KHR_mesh_quantization"));
    }
}
