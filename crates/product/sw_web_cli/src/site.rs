//! What the folder holds.

use crate::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use ww_si::Bytes;

/// The device APIs whose start pages load this app, `NAME-MAJOR.MINOR` as the page asks for them. The app takes the
/// device from what it answers, so one app serves them all; a new API version of a device gets a line here.
pub const API_PATHS: [&str; 2] = ["b135-0.14", "portwright-0.13"];

/// The manifest's name, at the top of the folder.
pub const MANIFEST: &str = "manifest.json";

/// The app's WebAssembly at most, compressed with brotli: what a first visit downloads. It leaves the build with every panel
/// about 8 % to grow.
pub const BROTLI_MAX: Bytes<u64> = Bytes::new(10 * 1024 * 1024);

/// The start page of the app's own site.
const INDEX: &str = include_str!("../site/index.html");

/// The app's icon, for the tab before the app is loaded.
const ICON: &[u8] = include_bytes!("../../scopewright/assets/icon_256.png");

/// Every file of the folder but the manifest itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// The app's version.
    pub version: String,
    /// The device APIs the folder serves.
    pub apis: Vec<String>,
    /// The files, by path.
    pub files: Vec<FileEntry>,
}

/// One file of the folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    /// Its path in the folder, with `/`.
    pub path: String,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its size in bytes compressed with gzip, level 9.
    pub gzip: u64,
    /// Its size in bytes compressed with brotli, quality 11.
    pub brotli: u64,
    /// Its SHA-256 in hex.
    pub sha256: String,
}

/// The folder of the app itself, of version `version`: its files never change once published.
#[must_use]
pub fn app_folder(version: &str) -> String {
    format!("app/{version}")
}

/// Writes the folder at `out` around the app's `module` and `wasm`; its manifest. `out` must be empty or new.
///
/// # Errors
///
/// [Error::File] for a file that cannot be written.
pub fn write(out: &Path, version: &str, module: &[u8], wasm: &[u8]) -> Result<Manifest, Error> {
    let app = app_folder(version);
    let icon = format!("{app}/icon.png");
    let index = INDEX.replace("{app}", &format!("{app}/scopewright.js")).replace("{icon}", &icon);
    let mut files = vec![
        (format!("{app}/scopewright.js"), module.to_vec()),
        (format!("{app}/scopewright_bg.wasm"), wasm.to_vec()),
        ("index.html".to_owned(), index.into_bytes()),
        (icon, ICON.to_vec()),
    ];
    for api in API_PATHS {
        let module = format!("export {{ default }} from \"../../{app}/scopewright.js\";\n");
        files.push((format!("ui/{api}/scopewright.js"), module.into_bytes()));
    }
    files.sort();
    let mut entries = Vec::with_capacity(files.len());
    for (path, bytes) in files {
        write_file(&out.join(&path), &bytes)?;
        entries.push(entry(path, &bytes)?);
    }
    let apis = API_PATHS.map(str::to_owned).to_vec();
    let manifest = Manifest { version: version.to_owned(), apis, files: entries };
    let mut json = serde_json::to_vec_pretty(&manifest).map_err(Error::Manifest)?;
    json.push(b'\n');
    write_file(&out.join(MANIFEST), &json)?;
    Ok(manifest)
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let at = |error| Error::File(path.to_owned(), error);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(at)?;
    }
    std::fs::write(path, bytes).map_err(at)
}

fn entry(path: String, bytes: &[u8]) -> Result<FileEntry, Error> {
    let failed = |error| Error::File(path.clone().into(), error);
    let gzip = gzip(bytes).map_err(failed)?;
    let brotli = brotli(bytes).map_err(failed)?;
    let mut sha256 = String::new();
    for byte in Sha256::digest(bytes) {
        write!(sha256, "{byte:02x}").expect("a string takes every write");
    }
    Ok(FileEntry { path, bytes: bytes.len() as u64, gzip, brotli, sha256 })
}

/// The size of `bytes` compressed with gzip.
fn gzip(bytes: &[u8]) -> std::io::Result<u64> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(bytes)?;
    Ok(out.finish()?.len() as u64)
}

/// The size of `bytes` compressed with brotli.
fn brotli(mut bytes: &[u8]) -> std::io::Result<u64> {
    let params = brotli::enc::BrotliEncoderParams { quality: 11, lgwin: 24, ..Default::default() };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut bytes, &mut out, &params)?;
    Ok(out.len() as u64)
}
