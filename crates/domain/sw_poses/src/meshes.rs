//! The meshes a robot names, each read through the folder the robot was read from.

use std::fmt;
use std::io;
use sw_mesh::{Format, InnerPath, Limits, Mesh, MeshError};
use sw_robot::{FilePath, Folder, FolderError, Part, Role, Shape};
use ww_si::Bytes;

/// Why a mesh of a robot is not there.
#[derive(Debug)]
pub enum MeshFault {
    /// The folder does not give its file.
    Folder(FolderError),
    /// The file is in no format that is read.
    NoMesh,
    /// The file does not read.
    Mesh(MeshError),
}

impl fmt::Display for MeshFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Folder(why) => why.fmt(f),
            Self::NoMesh => f.write_str("it is no mesh that is read: STL, glTF, OBJ, 3MF or COLLADA"),
            Self::Mesh(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for MeshFault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Folder(why) => Some(why),
            Self::NoMesh => None,
            Self::Mesh(why) => Some(why),
        }
    }
}

/// The files a mesh may name: those of the robot's folder, from the folder of the mesh on.
struct Beside<'a> {
    folder: &'a dyn Folder,
    /// The folder of the mesh in it; empty for the robot's own.
    inside: &'a str,
}

impl sw_mesh::Folder for Beside<'_> {
    fn read(&self, path: &InnerPath, most: Bytes<u64>) -> io::Result<Vec<u8>> {
        let whole = if self.inside.is_empty() {
            path.as_str().to_owned()
        } else {
            format!("{}/{}", self.inside, path.as_str())
        };
        let path = FilePath::new(&whole).map_err(io::Error::other)?;
        self.folder.read(&path, most).map_err(|why| match why {
            FolderError::Missing => io::ErrorKind::NotFound.into(),
            FolderError::Io(why) => why,
            other => io::Error::other(other),
        })
    }
}

/// Reads the mesh at `path` of `folder` within `limits`, with the files it names. It may wait for the disk.
///
/// # Errors
///
/// The file is not there, or it is no mesh that reads.
pub fn read(folder: &dyn Folder, path: &FilePath, limits: &Limits) -> Result<Mesh, MeshFault> {
    let bytes = folder.read(path, limits.file_max).map_err(MeshFault::Folder)?;
    let format = Format::of(path.as_str(), &bytes).ok_or(MeshFault::NoMesh)?;
    let inside = path.as_str().rsplit_once('/').map_or("", |(inside, _)| inside);
    sw_mesh::read(format, &bytes, &Beside { folder, inside }, limits).map_err(MeshFault::Mesh)
}

/// The shapes that show `part`: those meant to be seen, or those it touches with where it has no other.
pub fn drawn(part: &Part) -> impl Iterator<Item = &Shape> {
    let has_seen = part.shapes.iter().any(|shape| shape.role != Role::Touched);
    part.shapes.iter().filter(move |shape| !has_seen || shape.role != Role::Touched)
}
