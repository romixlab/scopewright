//! Meshes out of files (FILE-29): STL, glTF, OBJ, 3MF and COLLADA, read in plain Rust within limits.
//!
//! [read] takes the bytes of a file and gives a [`Mesh`]: corners with normals, triangles, and parts with a colour.
//! `read_file` does it for a path. A glTF or OBJ file may name other files; a [`Folder`] gives them, and nothing outside of it
//! can be named.
//!
//! | Format | Unit | Up | Colours |
//! |---|---|---|---|
//! | STL | not in the file | not in the file | none |
//! | OBJ | not in the file | not in the file | of the materials beside it |
//! | glTF, GLB | metre | Y | of the materials |
//! | 3MF | in the file, else millimetre as its standard says | Z | of objects and triangles |
//! | COLLADA | in the file, else metre as its standard says | in the file, else Y | of the materials |
//!
//! Nothing is guessed in silence. Where a file does not say its unit or its up axis, [`Mesh::unit`] and [`Mesh::up`] are none
//! and [`Mesh::size_text`] says so with the size, for a person to decide. What of a file is not in the mesh is in
//! [`Mesh::notes`]. [`Mesh::in_metres`] turns and scales a mesh once both are known.
//!
//! Files count as untrusted. A damaged, cut or huge one is a [`MeshError`], never a panic, and [`Limits`] are asked before the
//! memory is taken. Every reader has a fuzz target.

mod builder;
mod coarse;
mod collada;
mod error;
mod folder;
mod format;
mod gltf;
mod limits;
mod mesh;
mod obj;
mod place;
mod raw;
mod read;
mod stl;
mod threemf;
mod xml;

pub use coarse::COARSE_TRIANGLES_MAX;
pub use error::{MeshError, Spot};
#[cfg(not(target_arch = "wasm32"))]
pub use folder::DiskFolder;
pub use folder::{Folder, InnerPath, MemoryFolder};
pub use format::Format;
pub use limits::{COORDINATE_MAX, Level, Limits, MeshPart, Triangle, Vertex};
pub use mesh::{Colour, Extent, Mesh, Metres, Note, Part, Unit, UpAxis};
pub use read::read;
#[cfg(not(target_arch = "wasm32"))]
pub use read::read_file;
