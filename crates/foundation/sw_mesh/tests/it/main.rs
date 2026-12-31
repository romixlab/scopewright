//! Mesh files as programs write them, damaged ones, and what is made of them.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod coarse;
mod collada;
mod corpus;
mod files;
mod fuzzed;
mod gltf;
mod made;
mod obj;
mod stl;
mod threemf;

use sw_mesh::{Colour, Format, Limits, MemoryFolder, Mesh, MeshError};

/// Reads `bytes` with the usual limits and no file beside them.
fn read(format: Format, bytes: &[u8]) -> Result<Mesh, MeshError> {
    sw_mesh::read(format, bytes, &MemoryFolder::default(), &Limits::default())
}

/// The names, colours and numbers of triangles of the parts.
fn parts(mesh: &Mesh) -> Vec<(&str, Option<Colour>, usize)> {
    mesh.parts().iter().map(|part| (part.name.as_str(), part.colour, part.triangles.len())).collect()
}

/// The colour of a part: one that hides what is behind it.
#[expect(clippy::unnecessary_wraps, reason = "the colour of a part may be none")]
const fn solid(r: u8, g: u8, b: u8) -> Option<Colour> {
    Some(Colour { r, g, b, a: 255 })
}

/// The volume inside: right only where every triangle faces out.
fn volume(mesh: &Mesh) -> f64 {
    let at = |corner: u32| mesh.positions()[corner as usize].map(f64::from);
    let one = |triangle: &[u32; 3]| {
        let [[ax, ay, az], [bx, by, bz], [cx, cy, cz]] = triangle.map(at);
        (ax * (by * cz - bz * cy) + ay * (bz * cx - bx * cz) + az * (bx * cy - by * cx)) / 6.0
    };
    mesh.triangles().iter().map(one).sum()
}

/// Every prefix of `bytes`, in steps, is refused or read, without a panic.
fn cut_everywhere(format: Format, bytes: &[u8]) {
    for len in 0..bytes.len() {
        fuzzed::check(format, &bytes[..len]);
    }
}
