//! How much of a file is read: every reader stops at these, before it takes the memory.

use exact_units::{Bytes, Count};

exact_units::unit! {
    /// A count of triangles.
    pub struct Triangle = "triangle", base;
    /// A count of corners that triangles share.
    pub struct Vertex = "vertex", base;
    /// A count of parts of a mesh.
    pub struct MeshPart = "part", base;
    /// A count of levels of a tree in a file.
    pub struct Level = "level", base;
}

/// The farthest a corner may lie from zero, in the unit of its file.
pub const COORDINATE_MAX: f64 = 1e9;

/// What a file may ask for. The defaults suit a model on a desk PC; a setting may hold others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Bytes of the file, and of the files it names together.
    pub file_max: Bytes<u64>,
    /// Bytes that the packed parts of a 3MF file unpack to, together.
    pub unpacked_max: Bytes<u64>,
    /// Triangles, those without an area among them.
    pub triangles_max: Count<Triangle, u32>,
    /// Corners, each counted once for every direction its surfaces face.
    pub vertices_max: Count<Vertex, u32>,
    /// Parts, those without triangles among them.
    pub parts_max: Count<MeshPart, u32>,
    /// Levels of a tree: nodes in nodes, components in components.
    pub depth_max: Count<Level, u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            file_max: Bytes::new(384 << 20),
            unpacked_max: Bytes::new(384 << 20),
            triangles_max: Count::new(1_000_000),
            vertices_max: Count::new(3_000_000),
            parts_max: Count::new(10_000),
            depth_max: Count::new(32),
        }
    }
}
