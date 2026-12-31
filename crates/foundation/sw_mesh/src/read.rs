//! From a file to its mesh, whatever its format.

use crate::{Folder, Format, Limits, Mesh, MeshError, collada, gltf, obj, stl, threemf};

/// The mesh in `bytes`. Files that it names come from `folder`.
///
/// # Errors
///
/// The bytes are damaged, cut, past one of the `limits`, or hold no triangle. See [`MeshError`].
pub fn read(format: Format, bytes: &[u8], folder: &dyn Folder, limits: &Limits) -> Result<Mesh, MeshError> {
    if bytes.len() as u64 > limits.file_max.get() {
        return Err(MeshError::TooLong { what: "the file", most: limits.file_max });
    }
    match format {
        Format::Stl => stl::read(bytes, limits),
        Format::Gltf => gltf::read(bytes, folder, limits),
        Format::Obj => obj::read(bytes, folder, limits),
        Format::ThreeMf => threemf::read(bytes, limits),
        Format::Collada => collada::read(bytes, limits),
    }
}

#[cfg(not(target_arch = "wasm32"))]
/// Reads the mesh file at `path`. What it names is looked for in its own folder only.
///
/// It blocks on the disk and works for up to seconds: no place for it in a window's frame.
///
/// # Errors
///
/// See [`MeshError`].
pub fn read_file(path: &std::path::Path, limits: &Limits) -> Result<Mesh, MeshError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let refused = |source| MeshError::File { name: crate::error::shown(&name), source };
    let whole = path.canonicalize().map_err(refused)?;
    let folder = crate::DiskFolder::new(whole.parent().unwrap_or(&whole)).map_err(refused)?;
    let bytes = crate::folder::plain_file(&whole, limits.file_max).map_err(refused)?;
    let format = Format::of(&name, &bytes).ok_or(MeshError::expected("a mesh file"))?;
    read(format, &bytes, &folder, limits)
}
