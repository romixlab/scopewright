//! A robot or a mesh of this computer, looked at before it is taken into a project (FILE-31).
//!
//! [look] reads the file and all that it names out of one folder, which it never writes to, and says what is in it. [Look::puts]
//! are the files of the project it becomes, all in one folder below [MODELS]. A mesh alone gets a robot file of one part, which
//! says its unit and its up axis; the mesh itself stays as it is.

use crate::meshes::{self, MeshFault};
use crate::robot::{MODELS, told};
use crate::{Answer, kept};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use sw_capture::eventfull_store::Store;
use sw_data::names;
use sw_mesh::{Extent, Format, Limits, Triangle, Unit, UpAxis};
use sw_poses_api::{POSE_NAME_MAX, PoseErrorOwned};
use sw_robot::{FilePath, Folder, FolderError, Form, PathError, RobotError, What};
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// Most bytes of one import: the file and all that it names.
pub const IMPORT_BYTES_MAX: Bytes<u64> = Bytes::new(512 << 20);
/// Most lines of what is left out.
pub const LEFT_OUT_MAX: Count<Item, u32> = Count::new(500);
/// How the names of robot files end that no other import takes.
pub const ROBOT_ENDINGS: [&str; 3] = ["urdf", "sdf", "mjcf"];
/// How the names of MJCF files end mostly; most files that end so are no robot.
pub const XML_ENDING: &str = "xml";
/// The name of a robot that has none a project takes.
const NAMELESS: &str = "robot";

/// How the names of the files end that hold a robot or a mesh and nothing else.
pub fn endings() -> impl Iterator<Item = &'static str> {
    let meshes = Format::ALL.into_iter().flat_map(|format| format.extensions().iter().copied());
    ROBOT_ENDINGS.into_iter().chain(meshes)
}

/// Whether `file` holds a robot or a mesh, by its name.
#[must_use]
pub fn is_model(file: &Path) -> bool {
    file.extension()
        .is_some_and(|extension| endings().any(|ending| extension.eq_ignore_ascii_case(ending)))
}

/// Why a file is not taken in.
#[derive(Debug)]
pub enum ImportError {
    /// The folder of the file is not there.
    #[cfg(not(target_arch = "wasm32"))]
    Folder(std::io::Error),
    /// The path names no file.
    NoFile,
    /// The name of the file is not one that every system takes.
    Name(PathError),
    /// It is no robot that is read.
    Robot(RobotError),
    /// It is no mesh that is read.
    Mesh(MeshFault),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Folder(why) => write!(f, "its folder does not open: {why}"),
            Self::NoFile => f.write_str("the path names no file"),
            Self::Name(why) => why.fmt(f),
            Self::Robot(why) => why.fmt(f),
            Self::Mesh(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Folder(why) => Some(why),
            Self::NoFile => None,
            Self::Name(why) => Some(why),
            Self::Robot(why) => Some(why),
            Self::Mesh(why) => Some(why),
        }
    }
}

/// What a file holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Holds {
    /// A robot.
    Robot {
        /// Its parts.
        parts: Count<Item, u32>,
        /// Its joints that move.
        joints: Count<Item, u32>,
    },
    /// One mesh.
    Mesh {
        /// The unit the file says; `None` where a person has to.
        unit: Option<Unit>,
        /// The up axis the file says; `None` where a person has to.
        up: Option<UpAxis>,
        /// The box around it, in the unit of the file.
        extent: Extent,
    },
}

/// What a person says of a mesh whose file does not.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Said {
    /// What 1 stands for.
    pub unit: Unit,
    /// Which axis points up.
    pub up: UpAxis,
}

impl Default for Said {
    /// Millimetres with Z up, as most programs that draw parts write an STL.
    fn default() -> Self {
        Self { unit: Unit::MILLIMETRE, up: UpAxis::Z }
    }
}

/// A file of the project that an import makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Put<'l> {
    /// Its path in the project.
    pub path: String,
    /// What is in it.
    pub bytes: Cow<'l, [u8]>,
}

/// A robot or a mesh, looked at.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// What it holds.
    pub holds: Holds,
    /// Its triangles; none for shapes such as boxes.
    pub triangles: Count<Triangle, u64>,
    /// What of it is not read or not found, in words, at most [LEFT_OUT_MAX] lines.
    pub left_out: Vec<String>,
    /// The name of the folder its files come from.
    pub folder: Option<String>,
    /// The name that suits it in a project.
    pub name: String,
    /// The file that was picked, in the folder.
    file: FilePath,
    /// It and every file that it names, by their paths in the folder.
    files: BTreeMap<FilePath, Vec<u8>>,
    /// The files it names that are not there.
    missing: BTreeSet<String>,
}

/// A folder that keeps every file read from it, within [IMPORT_BYTES_MAX].
struct Taken<'a> {
    folder: &'a dyn Folder,
    files: RefCell<BTreeMap<FilePath, Vec<u8>>>,
}

impl Folder for Taken<'_> {
    fn name(&self) -> Option<&str> {
        self.folder.name()
    }

    fn check(&self, path: &FilePath) -> Result<(), FolderError> {
        self.folder.check(path)
    }

    fn read(&self, path: &FilePath, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError> {
        if let Some(bytes) = self.files.borrow().get(path) {
            return Ok(bytes.clone());
        }
        let taken: usize = self.files.borrow().values().map(Vec::len).sum();
        let left = IMPORT_BYTES_MAX.get().saturating_sub(taken as u64);
        let bytes = self.folder.read(path, Bytes::new(at_most.get().min(left)))?;
        self.files.borrow_mut().insert(path.clone(), bytes.clone());
        Ok(bytes)
    }
}

/// Reads the robot or the mesh `file` of `folder`, with all that it names. It may wait for the disk and work for long, so a
/// window calls it off its thread.
///
/// # Errors
///
/// It is neither, or does not read. A file that it names and that is missing or broken is no error: it is told as left out.
pub fn look(folder: &dyn Folder, file: &FilePath) -> Result<Look, ImportError> {
    let taken = Taken { folder, files: RefCell::default() };
    let look = Look {
        holds: Holds::Robot { parts: Count::new(0), joints: Count::new(0) },
        triangles: Count::new(0),
        left_out: Vec::new(),
        folder: folder.name().map(str::to_owned),
        name: String::new(),
        file: file.clone(),
        files: BTreeMap::new(),
        missing: BTreeSet::new(),
    };
    let ending = file.as_str().rsplit_once('.').map(|(_, ending)| ending.to_ascii_lowercase());
    let is_robot = ending.is_some_and(|ending| ending == XML_ENDING || ROBOT_ENDINGS.contains(&ending.as_str()));
    let mut look = if is_robot { look.robot(&taken) } else { look.mesh(&taken) }?;
    if look.left_out.len() > LEFT_OUT_MAX.get() as usize {
        look.left_out.truncate(LEFT_OUT_MAX.get() as usize);
        look.left_out.push(format!("only the first {} lines are kept", LEFT_OUT_MAX.get()));
    }
    look.files = taken.files.into_inner();
    Ok(look)
}

/// [look] at the file at `path` of this computer. Its folder is the one it lies in, or the one above where the file names meshes
/// that are only found from there, as in a package that keeps its robots in a folder `urdf`.
///
/// # Errors
///
/// As [look], and where the folder does not open.
#[cfg(not(target_arch = "wasm32"))]
pub fn look_on_disk(path: &Path) -> Result<Look, ImportError> {
    let (Some(folder), Some(file)) = (path.parent(), path.file_name()) else {
        return Err(ImportError::NoFile);
    };
    let from = |folder: &Path, file: &str| {
        let opened = sw_robot::DiskFolder::open(folder).map_err(ImportError::Folder)?;
        look(&opened, &FilePath::new(file).map_err(ImportError::Name)?)
    };
    let file = file.to_string_lossy();
    let near = from(folder, &file);
    let is_whole = near.as_ref().is_ok_and(|look| look.missing.is_empty());
    let (Some(above), Some(inside)) = (folder.parent(), folder.file_name()) else {
        return near;
    };
    if is_whole || matches!(near, Err(ImportError::Mesh(_))) {
        return near;
    }
    let wide = from(above, &format!("{}/{file}", inside.to_string_lossy()));
    match (near, wide) {
        (Ok(near), Ok(wide)) if wide.missing.len() < near.missing.len() => Ok(wide),
        (Err(_), Ok(wide)) => Ok(wide),
        (near, _) => near,
    }
}

impl Look {
    fn mesh(mut self, taken: &Taken<'_>) -> Result<Self, ImportError> {
        let mesh = meshes::read(taken, &self.file, &Limits::default()).map_err(ImportError::Mesh)?;
        self.holds = Holds::Mesh { unit: mesh.unit(), up: mesh.up(), extent: mesh.extent() };
        self.triangles = Count::new(mesh.triangles().len() as u64);
        self.left_out = mesh.notes().iter().map(ToString::to_string).collect();
        self.name = name_of(None, &self.file);
        Ok(self)
    }

    fn robot(mut self, taken: &Taken<'_>) -> Result<Self, ImportError> {
        let reading = sw_robot::read(taken, &self.file).map_err(ImportError::Robot)?;
        let robot = &reading.robot;
        self.holds = Holds::Robot {
            parts: Count::new(robot.parts().len() as u32),
            joints: Count::new(robot.joints().iter().filter(|joint| joint.kind.moves()).count() as u32),
        };
        self.name = name_of(robot.name(), &self.file);
        for note in &reading.notes.list {
            if let What::NoMesh { path } = &note.what {
                self.missing.insert(path.clone());
            }
            self.left_out.push(told(note));
        }
        let more = reading.notes.left_out.get();
        if more > 0 {
            self.left_out.push(format!("the robot file has {more} more such places, which are not kept"));
        }
        let shown: BTreeSet<_> = robot.parts().iter().flat_map(meshes::drawn).filter_map(|shape| mesh_of(&shape.form)).collect();
        let all = robot.parts().iter().flat_map(|part| &part.shapes).filter_map(|shape| mesh_of(&shape.form));
        for path in all.collect::<BTreeSet<_>>() {
            self.named_mesh(taken, path, shown.contains(path));
        }
        Ok(self)
    }

    /// Reads the mesh at `path`, which the robot names; its triangles count where it `is_shown`.
    fn named_mesh(&mut self, taken: &Taken<'_>, path: &FilePath, is_shown: bool) {
        match meshes::read(taken, path, &Limits::default()) {
            Ok(mesh) => {
                if is_shown {
                    self.triangles += Count::new(mesh.triangles().len() as u64);
                }
                self.left_out.extend(mesh.notes().iter().map(|note| format!("{path}: {note}")));
            }
            Err(why) => {
                if matches!(why, MeshFault::Folder(FolderError::Missing)) {
                    self.missing.insert(path.as_str().to_owned());
                }
                self.left_out.push(format!("the mesh {path} is left out: {why}"));
            }
        }
    }

    /// The files that the robot names and that its folder does not have.
    pub fn missing(&self) -> impl Iterator<Item = &str> {
        self.missing.iter().map(String::as_str)
    }

    /// How many bytes the import takes.
    #[must_use]
    pub fn size(&self) -> Bytes<u64> {
        Bytes::new(self.files.values().map(|bytes| bytes.len() as u64).sum())
    }

    /// The path of the robot file in a project that takes it in as `name`.
    #[must_use]
    pub fn robot_path(&self, name: &str) -> String {
        match self.holds {
            Holds::Robot { .. } => format!("{MODELS}/{name}/{}", self.file),
            Holds::Mesh { .. } => format!("{MODELS}/{name}/{name}.urdf"),
        }
    }

    /// The files of a project that takes it in as `name`, the robot file last: one that is there has all that it names. `said`
    /// counts for a mesh where its file does not say so.
    #[must_use]
    pub fn puts(&self, name: &str, said: Said) -> Vec<Put<'_>> {
        let named = self.files.iter().filter(|(path, _)| !(self.is_robot() && **path == self.file));
        let mut puts: Vec<Put<'_>> = named
            .map(|(path, bytes)| Put {
                path: format!("{MODELS}/{name}/{path}"),
                bytes: Cow::Borrowed(bytes.as_slice()),
            })
            .collect();
        let bytes = match self.holds {
            Holds::Robot { .. } => self.files.get(&self.file).map(|bytes| Cow::Borrowed(bytes.as_slice())),
            Holds::Mesh { unit, up, .. } => {
                // the mesh is read in the unit its file says, so the robot file scales only one that does not
                let scale = if unit.is_none() { said.unit.length().get() } else { 1.0 };
                Some(Cow::Owned(one_part(name, &self.file, (scale, up.unwrap_or(said.up))).into_bytes()))
            }
        };
        puts.extend(bytes.map(|bytes| Put { path: self.robot_path(name), bytes }));
        puts
    }

    const fn is_robot(&self) -> bool {
        matches!(self.holds, Holds::Robot { .. })
    }
}

/// The mesh file of `form`; `None` for another shape.
const fn mesh_of(form: &Form) -> Option<&FilePath> {
    match form {
        Form::Mesh { path, .. } => Some(path),
        _ => None,
    }
}

/// The name that suits a robot which its file calls `own`: that, else the name of `file`.
fn name_of(own: Option<&str>, file: &FilePath) -> String {
    let last = file.as_str().rsplit('/').next().unwrap_or_default();
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let suits = |name: &&str| name.len() <= POSE_NAME_MAX && names::check(name).is_ok();
    own.into_iter().chain([stem]).find(suits).unwrap_or(NAMELESS).to_owned()
}

/// Whether the project in `store` can take in a robot as `name`.
///
/// # Errors
///
/// [PoseErrorOwned::BadName], and [PoseErrorOwned::Taken] where a robot or a pose set has that name.
pub fn check_name(store: &Store, name: &str) -> Answer<()> {
    let set = kept::path_of(name)?;
    let there = store.paths_below(&format!("{MODELS}/{name}"), None, Count::new(1));
    if store.path_value(&set).is_some() || !there.paths.is_empty() {
        return Err(PoseErrorOwned::Taken);
    }
    Ok(())
}

/// A robot file called `name` whose only part is the mesh `file`, made larger by `scale` and turned so that its axis `up` points
/// along Z.
fn one_part(name: &str, file: &FilePath, (scale, up): (f64, UpAxis)) -> String {
    let quarter = std::f64::consts::FRAC_PI_2;
    let [roll, pitch] = match up {
        UpAxis::X => [0.0, -quarter],
        UpAxis::Y => [quarter, 0.0],
        UpAxis::Z => [0.0, 0.0],
    };
    let (name, file) = (escaped(name), escaped(file.as_str()));
    format!(
        "<?xml version=\"1.0\"?>\n<robot name=\"{name}\">\n  <link name=\"body\">\n    <visual>\n      \
         <origin xyz=\"0 0 0\" rpy=\"{roll} {pitch} 0\"/>\n      <geometry>\n        \
         <mesh filename=\"{file}\" scale=\"{scale} {scale} {scale}\"/>\n      </geometry>\n    </visual>\n  </link>\n</robot>\n"
    )
}

/// `text` as the value of an attribute.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{BRACKET_FILE, SHOWN_ARM_FILE};
    use sw_robot::{MemoryFolder, Placed};

    fn path(text: &str) -> FilePath {
        FilePath::new(text).expect("a path")
    }

    fn folder(files: &[(&str, &str)]) -> MemoryFolder {
        let mut folder = MemoryFolder::new(Some("bench".to_owned()));
        for (at, text) in files {
            folder.put(path(at), text.as_bytes().to_vec());
        }
        folder
    }

    /// Where the tip of the bracket, 40 along its own X, 10 along Y and 20 along Z, is in the robot that `look` becomes.
    fn tip(look: &Look, said: Said) -> [f64; 3] {
        let puts = look.puts("bracket", said);
        let mut made = MemoryFolder::new(None);
        for put in &puts {
            let inside = put.path.strip_prefix("files/models/bracket/").expect("in its folder");
            made.put(path(inside), put.bytes.to_vec());
        }
        let robot = sw_robot::read(&made, &path("bracket.urdf")).expect("a robot").robot;
        let shape = &robot.parts()[0].shapes[0];
        let Form::Mesh { path: file, scale } = &shape.form else {
            panic!("a mesh")
        };
        let mesh = meshes::read(&made, file, &Limits::default()).expect("a mesh");
        let most = mesh.positions().iter().find(|at| at[0] > 39.0).expect("the tip");
        let unit = mesh.unit().unwrap_or(Unit::METRE).length().get();
        let [x, y, z] = [0, 1, 2].map(|axis| sw_robot::Metres::bounded(f64::from(most[axis]) * unit * scale[axis]));
        let at = shape.place.point(sw_robot::Position { x, y, z });
        assert!(matches!(robot.pose(&[]).expect("stands").parts()[0], Placed::Known(_)));
        [at.x, at.y, at.z].map(|side| side.get())
    }

    fn is_near(one: [f64; 3], other: [f64; 3]) -> bool {
        one.iter().zip(other).all(|(one, other)| (one - other).abs() < 1e-6)
    }

    #[test]
    fn a_mesh_alone_gets_the_unit_and_the_axis_a_person_says() {
        let look = look(&folder(&[("bracket.stl", BRACKET_FILE)]), &path("bracket.stl")).expect("a mesh");
        assert!(matches!(look.holds, Holds::Mesh { unit: None, up: None, .. }), "{:?}", look.holds);
        assert_eq!((look.name.as_str(), look.triangles), ("bracket", Count::new(4)));
        let millimetres = tip(&look, Said::default());
        assert!(is_near(millimetres, [0.04, 0.01, 0.02]), "{millimetres:?}");
        let of = |up| tip(&look, Said { unit: Unit::CENTIMETRE, up });
        assert!(is_near(of(UpAxis::Y), [0.4, -0.2, 0.1]), "{:?}", of(UpAxis::Y));
        assert!(is_near(of(UpAxis::X), [-0.2, 0.1, 0.4]), "{:?}", of(UpAxis::X));
    }

    #[test]
    fn a_robot_brings_the_files_it_names_and_says_what_is_missing() {
        let files = [
            ("crane.urdf", SHOWN_ARM_FILE),
            ("parts/bracket.stl", BRACKET_FILE),
            ("notes.txt", "mine"),
        ];
        let whole = look(&folder(&files), &path("crane.urdf")).expect("a robot");
        assert_eq!(whole.holds, Holds::Robot { parts: Count::new(6), joints: Count::new(4) });
        assert_eq!((whole.triangles, whole.missing().count()), (Count::new(4), 0), "{:?}", whole.left_out);
        let paths: Vec<_> = whole.puts("crane", Said::default()).into_iter().map(|put| put.path).collect();
        assert_eq!(paths, ["files/models/crane/parts/bracket.stl", "files/models/crane/crane.urdf"], "no other file");

        let bare = look(&folder(&files[..1]), &path("crane.urdf")).expect("still a robot");
        assert_eq!(bare.missing().collect::<Vec<_>>(), ["parts/bracket.stl"]);
        assert!(bare.left_out.iter().any(|line| line.contains("parts/bracket.stl")), "{:?}", bare.left_out);
    }

    #[test]
    fn a_name_no_file_can_have_gives_way_to_that_of_the_file() {
        assert_eq!(name_of(Some("crane"), &path("a/b.urdf")), "crane");
        assert_eq!(name_of(Some("bench/crane"), &path("a/b.urdf")), "b");
        assert_eq!(name_of(None, &path("con.urdf")), NAMELESS);
    }

    #[test]
    fn only_files_of_robots_and_meshes_are_taken_from_a_drop() {
        for (name, wanted) in [
            ("a.URDF", true),
            ("a.stl", true),
            ("a.glb", true),
            ("a.xml", false),
            ("a.csv", false),
            ("urdf", false),
        ] {
            assert_eq!(is_model(Path::new(name)), wanted, "{name}");
        }
    }
}
