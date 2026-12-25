//! The saved layouts: one file each in the layouts folder, written whole or not at all.

use crate::{FILE_MAX, Layout, LayoutName, LayoutsError};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use sw_layouts_api::LAYOUTS_MAX;

/// The extension of a layout file.
pub const EXTENSION: &str = "json";
/// Most entries of the layouts folder looked at for the list.
const ENTRIES_SCANNED_MAX: usize = 4 * LAYOUTS_MAX;

/// The saved layouts in one folder.
#[derive(Clone, Debug)]
pub struct Shelf {
    folder: PathBuf,
}

impl Shelf {
    /// The layouts saved in `folder`, made on the first save.
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// The folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The names of the saved layouts, sorted; files that are no layout's are left out.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Io] when the folder cannot be read.
    pub fn names(&self) -> Result<Vec<LayoutName>, LayoutsError> {
        let entries = match fs::read_dir(&self.folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(LayoutsError::Io(e)),
        };
        let mut names = Vec::new();
        for entry in entries.take(ENTRIES_SCANNED_MAX) {
            let path = entry.map_err(LayoutsError::Io)?.path();
            if path.extension().and_then(|e| e.to_str()) != Some(EXTENSION) {
                continue;
            }
            if let Some(name) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| LayoutName::new(s).ok()) {
                names.push(name);
            }
        }
        names.sort();
        Ok(names)
    }

    /// The saved layout `name`.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Unknown] for no such layout, [LayoutsError::Format] for a file that is no layout.
    pub fn read(&self, name: &LayoutName) -> Result<Layout, LayoutsError> {
        read_file(&self.path(name)).map_err(|e| match e {
            LayoutsError::Io(io) if io.kind() == io::ErrorKind::NotFound => LayoutsError::Unknown,
            other => other,
        })
    }

    /// Saves `layout` as `name`, a new name.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Exists] for a name in use, [LayoutsError::TooMany] past [LAYOUTS_MAX] layouts.
    pub fn add(&self, name: &LayoutName, layout: &Layout) -> Result<(), LayoutsError> {
        if self.names()?.len() >= LAYOUTS_MAX {
            return Err(LayoutsError::TooMany { max: LAYOUTS_MAX });
        }
        let file = self.write_aside(layout)?;
        file.persist_noclobber(self.path(name)).map_err(|e| exists_or_io(e.error))?;
        Ok(())
    }

    /// Saves `layout` over the saved layout `name`.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Unknown] for no such layout.
    pub fn replace(&self, name: &LayoutName, layout: &Layout) -> Result<(), LayoutsError> {
        if !self.path(name).try_exists().map_err(LayoutsError::Io)? {
            return Err(LayoutsError::Unknown);
        }
        let file = self.write_aside(layout)?;
        file.persist(self.path(name)).map_err(|e| LayoutsError::Io(e.error))?;
        Ok(())
    }

    /// Renames the saved layout `from` to `to`, a new name.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Unknown] for no layout `from`, [LayoutsError::Exists] for a layout `to`.
    pub fn rename(&self, from: &LayoutName, to: &LayoutName) -> Result<(), LayoutsError> {
        fs::hard_link(self.path(from), self.path(to)).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => LayoutsError::Unknown,
            _ => exists_or_io(e),
        })?;
        fs::remove_file(self.path(from)).map_err(LayoutsError::Io)
    }

    /// Deletes the saved layout `name`.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Unknown] for no such layout.
    pub fn delete(&self, name: &LayoutName) -> Result<(), LayoutsError> {
        fs::remove_file(self.path(name)).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => LayoutsError::Unknown,
            _ => LayoutsError::Io(e),
        })
    }

    /// Writes the saved layout `name` to the new file `to`; never over a file there.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Unknown] for no such layout, [LayoutsError::Exists] for a file at `to`.
    pub fn export(&self, name: &LayoutName, to: &Path) -> Result<(), LayoutsError> {
        let bytes = self.read(name)?.to_bytes().map_err(LayoutsError::Format)?;
        let mut file = fs::OpenOptions::new().write(true).create_new(true).open(to).map_err(exists_or_io)?;
        file.write_all(&bytes).map_err(LayoutsError::Io)
    }

    /// Saves the layout file `from` under its file name.
    ///
    /// # Errors
    ///
    /// [LayoutsError::Name] for a file name that is no layout name, [LayoutsError::Format] for a file that is no
    /// layout, and the errors of [Self::add].
    pub fn import(&self, from: &Path) -> Result<LayoutName, LayoutsError> {
        let stem = from.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        let name = LayoutName::new(stem).map_err(LayoutsError::Name)?;
        let layout = read_file(from)?;
        self.add(&name, &layout)?;
        Ok(name)
    }

    /// The file of the layout `name`.
    fn path(&self, name: &LayoutName) -> PathBuf {
        self.folder.join(format!("{name}.{EXTENSION}"))
    }

    /// `layout` written whole to a hidden file in the folder, ready to take its name.
    fn write_aside(&self, layout: &Layout) -> Result<tempfile::NamedTempFile, LayoutsError> {
        let bytes = layout.to_bytes().map_err(LayoutsError::Format)?;
        fs::create_dir_all(&self.folder).map_err(LayoutsError::Io)?;
        let mut file = tempfile::Builder::new().prefix(".").tempfile_in(&self.folder).map_err(LayoutsError::Io)?;
        file.write_all(&bytes).map_err(LayoutsError::Io)?;
        file.as_file().sync_all().map_err(LayoutsError::Io)?;
        Ok(file)
    }
}

/// The layout in the file at `path`, read up to [FILE_MAX] and one byte more.
fn read_file(path: &Path) -> Result<Layout, LayoutsError> {
    let file = fs::File::open(path).map_err(LayoutsError::Io)?;
    let mut bytes = Vec::new();
    let limit = u64::from(FILE_MAX.get()) + 1;
    file.take(limit).read_to_end(&mut bytes).map_err(LayoutsError::Io)?;
    Layout::parse(&bytes).map_err(LayoutsError::Format)
}

/// [LayoutsError::Exists] for a file in the way, else the I/O error.
fn exists_or_io(e: io::Error) -> LayoutsError {
    match e.kind() {
        io::ErrorKind::AlreadyExists => LayoutsError::Exists,
        _ => LayoutsError::Io(e),
    }
}
