//! The folder a robot is read from: the only place its files come from.

use crate::file_path::FilePath;
use exact_units::Bytes;
use std::collections::BTreeMap;
use std::fmt;

/// Files that a robot file may name, and no others.
pub trait Folder {
    /// What the folder is called; `None` where it has no name.
    fn name(&self) -> Option<&str>;

    /// Whether there is such a file that may be read, without reading it.
    fn check(&self, path: &FilePath) -> Result<(), FolderError>;

    /// The bytes of the file, refused where there are more than `at_most`.
    fn read(&self, path: &FilePath, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError>;
}

/// Why a folder does not give a file.
#[derive(Debug)]
pub enum FolderError {
    /// It has no such file.
    Missing,
    /// A link leads out of the folder.
    Outside,
    /// It is no plain file: a folder, a device or a pipe.
    NotAFile,
    /// It is larger than such a file may be.
    TooLarge {
        /// The most it may have.
        at_most: Bytes<u64>,
    },
    /// The system could not read it.
    Io(std::io::Error),
}

impl fmt::Display for FolderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("the folder has no such file"),
            Self::Outside => f.write_str("it is a link that leads out of the robot's folder"),
            Self::NotAFile => f.write_str("it is no plain file"),
            Self::TooLarge { at_most } => write!(f, "it is larger than {at_most}"),
            Self::Io(_) => f.write_str("it cannot be read"),
        }
    }
}

impl std::error::Error for FolderError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(why) => Some(why),
            _ => None,
        }
    }
}

/// Files in memory, such as those a person picked in a browser.
#[derive(Debug, Clone, Default)]
pub struct MemoryFolder {
    name: Option<String>,
    files: BTreeMap<FilePath, Vec<u8>>,
}

impl MemoryFolder {
    /// An empty folder.
    pub fn new(name: Option<String>) -> Self {
        Self { name, files: BTreeMap::new() }
    }

    /// Puts a file into it, in place of one with the same path.
    pub fn put(&mut self, path: FilePath, bytes: Vec<u8>) {
        self.files.insert(path, bytes);
    }
}

fn len(bytes: &[u8]) -> Bytes<u64> {
    Bytes::new(bytes.len() as u64)
}

impl Folder for MemoryFolder {
    fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    fn check(&self, path: &FilePath) -> Result<(), FolderError> {
        self.files.get(path).map(|_| ()).ok_or(FolderError::Missing)
    }

    fn read(&self, path: &FilePath, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError> {
        let bytes = self.files.get(path).ok_or(FolderError::Missing)?;
        if len(bytes) > at_most {
            return Err(FolderError::TooLarge { at_most });
        }
        Ok(bytes.clone())
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use disk::DiskFolder;

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::{Folder, FolderError, len};
    use crate::file_path::FilePath;
    use exact_units::Bytes;
    use std::fs::File;
    use std::io::{self, Read};
    use std::path::{Path, PathBuf};

    /// A folder on a drive of this PC.
    #[derive(Debug, Clone)]
    pub struct DiskFolder {
        /// The folder itself, with every link followed.
        root: PathBuf,
        name: Option<String>,
    }

    impl DiskFolder {
        /// The folder at `path`.
        ///
        /// # Errors
        ///
        /// There is no such folder, or it cannot be read.
        pub fn open(path: &Path) -> io::Result<Self> {
            let root = path.canonicalize()?;
            if !root.is_dir() {
                return Err(io::ErrorKind::NotADirectory.into());
            }
            let name = root.file_name().map(|name| name.to_string_lossy().into_owned());
            Ok(Self { root, name })
        }

        /// Opens a file of the folder to read, such as a mesh a [`crate::Form::Mesh`] names.
        pub fn file(&self, path: &FilePath) -> Result<File, FolderError> {
            File::open(self.resolve(path)?).map_err(told)
        }

        /// Where the file really is, with every link followed; refused where that is outside the folder.
        fn resolve(&self, path: &FilePath) -> Result<PathBuf, FolderError> {
            // name by name: a path with "/" in it is not split on every system
            let mut at = self.root.clone();
            at.extend(path.names());
            let real = at.canonicalize().map_err(told)?;
            if !real.starts_with(&self.root) {
                return Err(FolderError::Outside);
            }
            // a pipe would hold the reader up for ever, so it is not even opened
            if !real.metadata().map_err(told)?.is_file() {
                return Err(FolderError::NotAFile);
            }
            Ok(real)
        }
    }

    fn told(why: io::Error) -> FolderError {
        match why.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => FolderError::Missing,
            _ => FolderError::Io(why),
        }
    }

    impl Folder for DiskFolder {
        fn name(&self) -> Option<&str> {
            self.name.as_deref()
        }

        fn check(&self, path: &FilePath) -> Result<(), FolderError> {
            self.resolve(path).map(|_| ())
        }

        fn read(&self, path: &FilePath, at_most: Bytes<u64>) -> Result<Vec<u8>, FolderError> {
            let mut bytes = Vec::new();
            // one byte more than allowed tells a file that is too large, also one that grows
            let most = at_most.get().saturating_add(1);
            self.file(path)?.take(most).read_to_end(&mut bytes).map_err(told)?;
            if len(&bytes) > at_most {
                return Err(FolderError::TooLarge { at_most });
            }
            Ok(bytes)
        }
    }
}
