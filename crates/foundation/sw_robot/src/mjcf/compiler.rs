//! The element `<compiler>`: how the numbers and paths of a file are meant.

use crate::error::RobotError;
use crate::file_path::FilePath;
use crate::notes::{Notes, What};
use crate::place::Axis;
use crate::units::{Radians, radians};
use crate::xml::El;

/// How the numbers and paths of a file are meant.
pub(super) struct Compiler<'a> {
    is_degrees: bool,
    /// The axes of `euler` in turn, and whether each turns with the thing or stays where it is.
    pub(super) euler: [(Axis, Follows); 3],
    mesh_folder: Option<&'a str>,
    drops_folders: bool,
    /// Whether a joint with a range is limited without saying so.
    pub(super) limits_by_range: bool,
}

/// What an axis of `euler` moves with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Follows {
    /// With what is turned.
    Thing,
    /// With nothing.
    Nothing,
}

impl<'a> Compiler<'a> {
    /// The settings of all these elements; the last to say something counts.
    pub(super) fn read(elements: impl Iterator<Item = El<'a>>, notes: &mut Notes) -> Result<Self, RobotError> {
        let mut read = Self {
            is_degrees: true,
            euler: [(Axis::X, Follows::Thing), (Axis::Y, Follows::Thing), (Axis::Z, Follows::Thing)],
            mesh_folder: None,
            drops_folders: false,
            limits_by_range: true,
        };
        let (mut assets, mut meshes) = (None, None);
        for element in elements {
            read.numbers(element)?;
            assets = element.attribute("assetdir").or(assets);
            meshes = element.attribute("meshdir").or(meshes);
            read.drops_folders = flag(element, "strippath")?.unwrap_or(read.drops_folders);
            read.limits_by_range = flag(element, "autolimits")?.unwrap_or(read.limits_by_range);
            for name in ["alignfree", "fusestatic", "discardvisual"] {
                if flag(element, name)? == Some(true) {
                    notes.tell(What::Setting { name }, element);
                }
            }
        }
        read.mesh_folder = meshes.or(assets).filter(|folder| !folder.is_empty());
        Ok(read)
    }

    fn numbers(&mut self, element: El<'_>) -> Result<(), RobotError> {
        match element.attribute("angle") {
            None => {}
            Some("degree") => self.is_degrees = true,
            Some("radian") => self.is_degrees = false,
            Some(other) => return Err(element.bad("angle", other)),
        }
        if let Some(other) = element.attribute("coordinate").filter(|coordinate| *coordinate != "local") {
            return Err(element.bad("coordinate", other));
        }
        if let Some(order) = element.attribute("eulerseq") {
            let axes = order.chars().take(4).map(axis).collect::<Option<Vec<_>>>();
            let axes = axes.and_then(|axes| axes.try_into().ok());
            self.euler = axes.ok_or_else(|| element.bad("eulerseq", order))?;
        }
        Ok(())
    }

    /// An angle of the file.
    pub(super) fn angle(&self, number: f64) -> Radians {
        radians(if self.is_degrees { number.to_radians() } else { number })
    }

    /// The file of the mesh that `element` names `name`, where `main` is the main file.
    pub(super) fn mesh_file(&self, element: El<'_>, name: &str, main: &FilePath) -> Result<FilePath, RobotError> {
        // checked by itself first: behind the folder an absolute path would look like one inside it
        let file = element.path(name)?;
        let name = if self.drops_folders { file.last() } else { file.as_str() };
        match self.mesh_folder {
            Some(folder) => element.beside(main, &format!("{folder}/{name}")),
            None => element.beside(main, name),
        }
    }
}

fn axis(letter: char) -> Option<(Axis, Follows)> {
    let axis = match letter.to_ascii_lowercase() {
        'x' => Axis::X,
        'y' => Axis::Y,
        'z' => Axis::Z,
        _ => return None,
    };
    Some((
        axis,
        if letter.is_ascii_lowercase() {
            Follows::Thing
        } else {
            Follows::Nothing
        },
    ))
}

fn flag(element: El<'_>, name: &'static str) -> Result<Option<bool>, RobotError> {
    match element.attribute(name) {
        None => Ok(None),
        Some("true") => Ok(Some(true)),
        Some("false") => Ok(Some(false)),
        Some(other) => Err(element.bad(name, other)),
    }
}
