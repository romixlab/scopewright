//! Meshes: the elements `<mesh>` of `<asset>`.

use super::compiler::Compiler;
use super::defaults::{Classes, Styled};
use crate::error::{RobotError, Why};
use crate::file_path::{FilePath, told};
use crate::folder::{Folder, FolderError};
use crate::notes::{Notes, What};
use crate::place::{Place, Position, Turn};
use crate::tree::Form;
use crate::xml::El;
use std::collections::HashMap;

/// The meshes of a file by name.
pub(super) struct Meshes {
    named: HashMap<String, Found>,
}

/// What a name of a mesh stands for.
#[derive(Clone)]
pub(super) enum Found {
    Shown(Mesh),
    /// It cannot be shown, which is noted.
    Hidden,
}

/// A mesh, and where its own origin lies in the shape that shows it.
#[derive(Clone)]
pub(super) struct Mesh {
    pub(super) form: Form,
    pub(super) place: Place,
}

impl Meshes {
    /// Reads the meshes among the assets, with the main file and its folder.
    pub(super) fn read<'a>(
        assets: impl Iterator<Item = El<'a>>,
        (compiler, classes): (&Compiler<'a>, &Classes<'a>),
        (main, folder): (&FilePath, &dyn Folder),
        notes: &mut Notes,
    ) -> Result<Self, RobotError> {
        let mut named = HashMap::new();
        for asset in assets {
            let file = asset.attribute("file");
            if asset.tag() != "mesh" {
                notes.unread(asset);
                continue;
            }
            let path = file.map(|file| compiler.mesh_file(asset, file, main)).transpose()?;
            // without a name it has that of its file, up to the last dot
            let of_file = path.as_ref().map(|path| path.last().rsplit_once('.').map_or(path.last(), |(name, _)| name));
            let name = asset.attribute("name").or(of_file);
            let name = name.ok_or_else(|| asset.refuse(Why::Missing { what: "name" }))?.to_owned();
            if named.contains_key(&name) {
                return Err(asset.bad("the name of a second mesh", &name));
            }
            let mesh = if let Some(path) = path {
                mesh(&classes.style(asset, None)?, path, folder, notes)?
            } else {
                // made of numbers in the file, or by a formula
                notes.unread(asset);
                Found::Hidden
            };
            named.insert(name, mesh);
        }
        Ok(Self { named })
    }

    /// What stands under this name.
    pub(super) fn get(&self, name: &str) -> Option<&Found> {
        self.named.get(name)
    }
}

fn mesh(asset: &Styled<'_>, path: FilePath, folder: &dyn Folder, notes: &mut Notes) -> Result<Found, RobotError> {
    let element = asset.element;
    let scale = asset.numbers("scale")?.unwrap_or([1.0; 3]);
    if scale.contains(&0.0) {
        return Err(asset.bad("scale"));
    }
    let Some(place) = place(asset, scale)? else {
        notes.tell(What::Skewed { path: told(path.as_str()) }, element);
        return Ok(Found::Hidden);
    };
    match folder.check(&path) {
        Ok(()) => Ok(Found::Shown(Mesh { form: Form::Mesh { path, scale }, place })),
        Err(FolderError::Missing) => {
            notes.tell(What::NoMesh { path: told(path.as_str()) }, element);
            Ok(Found::Hidden)
        }
        Err(why) => Err(element.refuse(Why::Named { path, why })),
    }
}

/// Where the scaled mesh lies: the file moves it by `refpos` back, turns it by `refquat` back and scales it, in this
/// order. `None` where it scales a turned mesh unevenly, which no place can say.
fn place(asset: &Styled<'_>, scale: [f64; 3]) -> Result<Option<Place>, RobotError> {
    let turn = match asset.numbers("refquat")? {
        Some(quaternion) => Turn::from_wxyz(quaternion).ok_or_else(|| asset.bad("refquat"))?.back(),
        None => Turn::NONE,
    };
    let [sx, sy, sz] = scale;
    if turn != Turn::NONE.back() && turn != Turn::NONE && scale != [sx; 3] {
        return Ok(None);
    }
    let [x, y, z] = asset.numbers("refpos")?.unwrap_or_default();
    Ok(Some(Place { at: turn.apply(Position::of([-x * sx, -y * sy, -z * sz])), turn }))
}
