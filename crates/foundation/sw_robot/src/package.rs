//! Names of files that start with a package or a model instead of a folder.

use crate::error::{RobotError, Why};
use crate::file_path::{FilePath, told};
use crate::folder::{Folder, FolderError};
use crate::notes::{Notes, What};
use crate::xml::El;

/// The names a mesh in a package starts with.
const PACKAGES: [&str; 2] = ["package://", "model://"];

/// Where the mesh `name` may be, the likeliest first; `what` is where `element` names it.
///
/// A package is a folder with its name. The folder that was picked holds it, or is it, maybe under another name.
pub(crate) fn places(element: El<'_>, what: &'static str, name: &str, folder: &dyn Folder) -> Result<Vec<FilePath>, RobotError> {
    if let Some(inside) = PACKAGES.iter().find_map(|start| name.strip_prefix(start)) {
        let whole = element.path(inside)?;
        let Some((package, rest)) = whole.as_str().split_once('/') else {
            return Err(element.bad(what, name));
        };
        let rest = element.path(rest)?;
        return Ok(if folder.name() == Some(package) {
            vec![rest, whole]
        } else {
            vec![whole, rest]
        });
    }
    // file:// is followed by an absolute path, and any other scheme names another PC
    if let Some((_, path)) = name.split_once("://") {
        return Err(element.path(&format!("/{path}")).err().unwrap_or_else(|| element.bad(what, name)));
    }
    Ok(vec![element.beside(element.file(), name)?])
}

/// The file of the mesh that `element` names by the text `name` at `what`; `None` where the folder has none, which is noted.
pub(crate) fn mesh_in(
    folder: &dyn Folder,
    element: El<'_>,
    (what, name): (&'static str, &str),
    notes: &mut Notes,
) -> Result<Option<FilePath>, RobotError> {
    for path in places(element, what, name, folder)? {
        match folder.check(&path) {
            Ok(()) => return Ok(Some(path)),
            Err(FolderError::Missing) => {}
            Err(why) => return Err(element.refuse(Why::Named { path, why })),
        }
    }
    notes.tell(What::NoMesh { path: told(name) }, element);
    Ok(None)
}
