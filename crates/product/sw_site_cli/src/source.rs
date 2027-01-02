//! What the pages are made of, read from the repository.

use crate::Error;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use ww_si::Bytes;

/// A source at most: the changelog is the largest, with less than a tenth of it.
pub(crate) const SOURCE_MAX: Bytes<u64> = Bytes::new(4 * 1024 * 1024);

/// The logos the pages show, in `assets/logo/trigger`.
const LOGOS: [&str; 3] = ["icon-small.svg", "wordmark-dark.svg", "wordmark.svg"];

/// What the pages are made of.
#[derive(Debug, Clone)]
pub struct Sources {
    /// The version of the workspace.
    pub version: String,
    /// What stands around each page.
    pub layout: String,
    /// The pages, by file name.
    pub pages: BTreeMap<String, String>,
    /// The style, fonts, scripts and logos, by file name.
    pub assets: BTreeMap<String, Vec<u8>>,
    /// The files of the features.
    pub features: Vec<String>,
    /// `CHANGELOG.md`.
    pub changelog: String,
    /// `README.md`, which has the command that installs the app.
    pub readme: String,
}

impl Sources {
    /// Reads them from the repository at `root`. The version is this crate's: the workspace has one.
    ///
    /// # Errors
    ///
    /// [`Error::File`] and [`Error::TooLarge`], of the first file that cannot be read.
    pub fn read(root: &Path) -> Result<Self, Error> {
        let site = root.join("site");
        let mut assets = by_name(&site.join("assets"), read)?;
        for logo in LOGOS {
            assets.insert(logo.to_owned(), read(&root.join("assets/logo/trigger").join(logo))?);
        }
        Ok(Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            layout: text(&site.join("layout.html"))?,
            pages: by_name(&site.join("pages"), text)?,
            assets,
            features: features(&root.join("features"))?,
            changelog: text(&root.join("CHANGELOG.md"))?,
            readme: text(&root.join("README.md"))?,
        })
    }
}

/// What `read` makes of each file in `folder`, by the file's name.
fn by_name<T>(folder: &Path, read: impl Fn(&Path) -> Result<T, Error>) -> Result<BTreeMap<String, T>, Error> {
    files(folder)?.iter().map(|path| Ok((name(path), read(path)?))).collect()
}

/// The feature files in the areas of `folder`.
fn features(folder: &Path) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    for area in entries(folder)?.into_iter().filter(|path| path.is_dir()) {
        let files = files(&area)?.into_iter().filter(|path| path.extension().is_some_and(|kind| kind == "md"));
        found.extend(files.map(|path| text(&path)).collect::<Result<Vec<_>, _>>()?);
    }
    Ok(found)
}

/// What lies in `folder`, by name.
fn entries(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    let failed = |error| Error::File(folder.to_owned(), error);
    let found = std::fs::read_dir(folder).map_err(failed)?;
    let mut found = found.map(|entry| entry.map(|entry| entry.path())).collect::<Result<Vec<_>, _>>().map_err(failed)?;
    found.sort();
    Ok(found)
}

fn files(folder: &Path) -> Result<Vec<PathBuf>, Error> {
    Ok(entries(folder)?.into_iter().filter(|path| path.is_file()).collect())
}

fn name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// The bytes of the file at `path`.
///
/// # Errors
///
/// [`Error::File`], or [`Error::TooLarge`] past [`SOURCE_MAX`].
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, Error> {
    let failed = |error| Error::File(path.to_owned(), error);
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(failed)?;
    file.take(SOURCE_MAX.get() + 1).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() as u64 > SOURCE_MAX.get() {
        return Err(Error::TooLarge(path.to_owned(), SOURCE_MAX));
    }
    Ok(bytes)
}

fn text(path: &Path) -> Result<String, Error> {
    let not_text = |error| Error::File(path.to_owned(), std::io::Error::new(std::io::ErrorKind::InvalidData, error));
    String::from_utf8(read(path)?).map_err(not_text)
}
