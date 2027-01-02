//! What the pages are made of, read from the repository.

use crate::Error;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use ww_si::Bytes;

/// A source at most: the changelog is the largest, with less than a tenth of it.
pub(crate) const SOURCE_MAX: Bytes<u64> = Bytes::new(4 * 1024 * 1024);

/// The folder of the logos.
const LOGOS: &str = "assets/logo/trigger";

/// The icon that a browser shows for a page.
const ICON: &str = "icon-small.svg";

/// The list of the pictures, which lies beside them.
const SHOTS: &str = "shots.json";

/// What the pages are made of.
#[derive(Debug, Clone)]
pub struct Sources {
    /// The version of the workspace.
    pub version: String,
    /// What stands around each page.
    pub layout: String,
    /// The pages: each by its file name, or as `FOLDER/page.html`.
    pub pages: BTreeMap<String, String>,
    /// The other files in the folders of pages, by `FOLDER/NAME.html`.
    pub sections: BTreeMap<String, String>,
    /// The style sheets, by file name.
    pub styles: BTreeMap<String, String>,
    /// The scripts, by their path in `site/scripts`.
    pub scripts: BTreeMap<String, String>,
    /// `site/site.toml`: the styles and scripts that every page loads.
    pub site: String,
    /// `site/facts.toml`: what the pages tell of the app.
    pub facts: String,
    /// `site/places.toml`: where the pages show the pictures.
    pub places: String,
    /// `site/pictures/shots.json`: what each picture shows.
    pub shots: String,
    /// The pictures and films, by file name; each its bytes, or the pointer that Git LFS left in its place.
    pub pictures: BTreeMap<String, Vec<u8>>,
    /// The name of the app as a drawing, in SVG for a light page.
    pub logo: String,
    /// The fonts, the icon and the single scripts, by file name.
    pub assets: BTreeMap<String, Vec<u8>>,
    /// The files of the features, by their path in the repository.
    pub features: BTreeMap<String, String>,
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
        let (pages, sections) = pages(&site.join("pages"))?;
        let (pictures, shots) = pictures(&site.join("pictures"))?;
        let [layout, lists, facts, places] = texts(&site, ["layout.html", "site.toml", "facts.toml", "places.toml"])?;
        let [changelog, readme] = texts(root, ["CHANGELOG.md", "README.md"])?;
        Ok(Self {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            layout,
            pages,
            sections,
            styles: by_name(&site.join("styles"), text)?,
            scripts: with_folders(&site.join("scripts"))?,
            site: lists,
            facts,
            places,
            shots,
            pictures,
            logo: text(&root.join(LOGOS).join("wordmark.svg"))?,
            assets: assets(root)?,
            features: features(&root.join("features"))?,
            changelog,
            readme,
        })
    }
}

/// The single files of the site, and the icon from the logos.
fn assets(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, Error> {
    let mut found = by_name(&root.join("site/assets"), read)?;
    found.insert(ICON.to_owned(), read(&root.join(LOGOS).join(ICON))?);
    Ok(found)
}

/// The pictures in `folder`, and their list.
fn pictures(folder: &Path) -> Result<(BTreeMap<String, Vec<u8>>, String), Error> {
    let mut found = by_name(folder, read)?;
    found.remove(SHOTS);
    Ok((found, text(&folder.join(SHOTS))?))
}

/// The texts of the files `names` in `folder`, in their order.
fn texts<const N: usize>(folder: &Path, names: [&str; N]) -> Result<[String; N], Error> {
    let mut found = [const { String::new() }; N];
    for (found, name) in found.iter_mut().zip(names) {
        *found = text(&folder.join(name))?;
    }
    Ok(found)
}

/// What `read` makes of each file in `folder`, by the file's name.
fn by_name<T>(folder: &Path, read: impl Fn(&Path) -> Result<T, Error>) -> Result<BTreeMap<String, T>, Error> {
    files(folder)?.iter().map(|path| Ok((name(path), read(path)?))).collect()
}

/// The files of `folder` and of the folders in it, by their paths from it.
fn with_folders(folder: &Path) -> Result<BTreeMap<String, String>, Error> {
    let mut found = by_name(folder, text)?;
    for inner in entries(folder)?.into_iter().filter(|path| path.is_dir()) {
        let files = by_name(&inner, text)?.into_iter();
        found.extend(files.map(|(file, text)| (format!("{}/{file}", name(&inner)), text)));
    }
    Ok(found)
}

/// Text files by name.
type Texts = BTreeMap<String, String>;

/// The pages in `folder`, and the sections of those that are folders.
fn pages(folder: &Path) -> Result<(Texts, Texts), Error> {
    let is_page = |name: &String| !name.contains('/') || name.ends_with("/page.html");
    Ok(with_folders(folder)?.into_iter().partition(|(name, _)| is_page(name)))
}

/// The feature files in the areas of `folder`, by their paths from the root of the repository.
fn features(folder: &Path) -> Result<BTreeMap<String, String>, Error> {
    let mut found = BTreeMap::new();
    for area in entries(folder)?.into_iter().filter(|path| path.is_dir()) {
        let files = files(&area)?.into_iter().filter(|path| path.extension().is_some_and(|kind| kind == "md"));
        for path in files {
            found.insert(format!("features/{}/{}", name(&area), name(&path)), text(&path)?);
        }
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
    file.take(SOURCE_MAX.saturating_add(Bytes::new(1)).get()).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.len() as u64 > SOURCE_MAX.get() {
        return Err(Error::TooLarge(path.to_owned(), SOURCE_MAX));
    }
    Ok(bytes)
}

fn text(path: &Path) -> Result<String, Error> {
    let not_text = |error| Error::File(path.to_owned(), std::io::Error::new(std::io::ErrorKind::InvalidData, error));
    String::from_utf8(read(path)?).map_err(not_text)
}
