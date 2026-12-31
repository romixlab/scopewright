//! The files beside a mesh that it may name: only those of the folder that was given.

use crate::MeshError;
use crate::error::shown;
use exact_units::Bytes;
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};

/// The place of a file inside a folder: names between slashes, none of them a way out.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct InnerPath(String);

impl InnerPath {
    /// The place `name` says, as a mesh file writes it.
    ///
    /// # Errors
    ///
    /// [`MeshError::Outside`] for `..`, a path from the root, a drive, an address with a scheme, a backslash, a control
    /// character, and no name at all.
    pub fn new(name: &str) -> Result<Self, MeshError> {
        let is_bad = |c: char| c.is_control() || c == '\\' || c == ':';
        if name.starts_with('/') || name.contains(is_bad) {
            return Err(MeshError::Outside(shown(name)));
        }
        let steps: Vec<&str> = name.split('/').filter(|step| !step.is_empty() && *step != ".").collect();
        if steps.is_empty() || steps.contains(&"..") {
            return Err(MeshError::Outside(shown(name)));
        }
        Ok(Self(steps.join("/")))
    }

    /// The place an address in a glTF file says, with `%20` and the like put back first.
    pub(crate) fn of_uri(uri: &str) -> Result<Self, MeshError> {
        let outside = || MeshError::Outside(shown(uri));
        let mut bytes = Vec::new();
        let mut rest = uri.bytes();
        while let Some(byte) = rest.next() {
            let byte = if byte == b'%' {
                let mut digit = || rest.next().and_then(|digit| char::from(digit).to_digit(16));
                let (high, low) = (digit().ok_or_else(outside)?, digit().ok_or_else(outside)?);
                (high * 16 + low) as u8
            } else {
                byte
            };
            bytes.push(byte);
        }
        Self::new(std::str::from_utf8(&bytes).ok().ok_or_else(outside)?)
    }

    /// The names between slashes.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Where a reader gets the other files that a mesh names.
pub trait Folder {
    /// The bytes of a file in the folder.
    ///
    /// # Errors
    ///
    /// The file is not there, lies outside of the folder by a link, is no plain file, or is longer than `most`.
    fn read(&self, path: &InnerPath, most: Bytes<u64>) -> std::io::Result<Vec<u8>>;
}

/// Files held in memory, by their place: what a browser was given, and what tests make.
#[derive(Debug, Clone, Default)]
pub struct MemoryFolder {
    /// The bytes of each file.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Folder for MemoryFolder {
    fn read(&self, path: &InnerPath, most: Bytes<u64>) -> std::io::Result<Vec<u8>> {
        let bytes = self.files.get(path.as_str()).ok_or(ErrorKind::NotFound)?;
        if bytes.len() as u64 > most.get() {
            return Err(too_long());
        }
        Ok(bytes.clone())
    }
}

fn too_long() -> Error {
    Error::new(ErrorKind::FileTooLarge, "the file is too long")
}

#[cfg(not(target_arch = "wasm32"))]
pub use disk::DiskFolder;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use disk::plain_file;

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::{Folder, InnerPath, too_long};
    use exact_units::Bytes;
    use std::fs::File;
    use std::io::{Error, ErrorKind, Read as _};
    use std::path::{Path, PathBuf};

    /// A folder on the disk. A link that leads out of it is refused.
    #[derive(Debug, Clone)]
    pub struct DiskFolder {
        /// The folder with every link followed.
        root: PathBuf,
    }

    impl DiskFolder {
        /// The folder at `root`.
        ///
        /// # Errors
        ///
        /// It is not there.
        pub fn new(root: &Path) -> std::io::Result<Self> {
            Ok(Self { root: root.canonicalize()? })
        }
    }

    impl Folder for DiskFolder {
        fn read(&self, path: &InnerPath, most: Bytes<u64>) -> std::io::Result<Vec<u8>> {
            // every link followed first, then compared: what is opened is what was compared
            let whole = self.root.join(path.as_str()).canonicalize()?;
            if !whole.starts_with(&self.root) {
                return Err(Error::new(ErrorKind::PermissionDenied, "it lies outside of the folder"));
            }
            plain_file(&whole, most)
        }
    }

    /// The bytes of a plain file: a pipe or a device would hold the reader up for ever.
    pub(crate) fn plain_file(path: &Path, most: Bytes<u64>) -> std::io::Result<Vec<u8>> {
        if !path.metadata()?.is_file() {
            return Err(Error::new(ErrorKind::InvalidInput, "it is no plain file"));
        }
        let mut bytes = Vec::new();
        File::open(path)?.take(most.get().saturating_add(1)).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > most.get() {
            return Err(too_long());
        }
        Ok(bytes)
    }
}

/// What is still left of the bytes that the files of one mesh may have together.
pub(crate) struct Budget<'f> {
    folder: &'f dyn Folder,
    left: u64,
    most: Bytes<u64>,
}

impl<'f> Budget<'f> {
    /// `taken` bytes are read already.
    pub(crate) fn new(folder: &'f dyn Folder, taken: usize, most: Bytes<u64>) -> Self {
        Self { folder, left: most.get().saturating_sub(taken as u64), most }
    }

    /// Takes so many bytes off; refused where they are not left.
    pub(crate) fn take(&mut self, taken: Bytes<u64>) -> Result<(), MeshError> {
        let too_long = MeshError::TooLong { what: "the file with those it names", most: self.most };
        self.left = self.left.checked_sub(taken.get()).ok_or(too_long)?;
        Ok(())
    }

    /// The bytes of a file, at most `most` of them.
    pub(crate) fn read(&mut self, path: &InnerPath, most: Bytes<u64>) -> std::io::Result<Vec<u8>> {
        let bytes = self.folder.read(path, Bytes::new(most.get().min(self.left)))?;
        self.left = self.left.saturating_sub(bytes.len() as u64);
        Ok(bytes)
    }

    /// As many bytes as are left.
    pub(crate) const fn left(&self) -> Bytes<u64> {
        Bytes::new(self.left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_out_is_refused() {
        let ways = [
            "../x.bin",
            "a/../../x",
            "/etc/passwd",
            "C:/x",
            "c:x",
            "a\\..\\x",
            "file:///etc/passwd",
            "http://a/b",
            "",
            ".",
            "a\0b",
        ];
        for way in ways {
            assert!(matches!(InnerPath::new(way), Err(MeshError::Outside(_))), "{way:?}");
        }
        for way in ["%2e%2e/x", "%2Fetc/passwd", "a%5c..%5cx", "%", "%4", "%zz", "%ff"] {
            assert!(matches!(InnerPath::of_uri(way), Err(MeshError::Outside(_))), "{way:?}");
        }
    }

    #[test]
    fn a_place_inside_is_taken() {
        assert_eq!(InnerPath::new("./a//b.bin").expect("inside").as_str(), "a/b.bin");
        assert_eq!(InnerPath::of_uri("my%20mesh.bin").expect("inside").as_str(), "my mesh.bin");
        assert_eq!(InnerPath::new("..bin").expect("inside").as_str(), "..bin");
    }
}
