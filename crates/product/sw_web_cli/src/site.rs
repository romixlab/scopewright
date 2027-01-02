//! What the folder holds.

use crate::Error;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use ww_si::Bytes;

/// The device APIs whose start pages load this app, `NAME-MAJOR.MINOR` as the page asks for them. The app takes the
/// device from what it answers, so one app serves them all; a new API version of a device gets a line here.
pub const API_PATHS: [&str; 2] = ["b135-0.14", "portwright-0.13"];

/// The libraries whose version decides which API paths this app can serve.
///
/// A device of Portwright leaves the traits of `portwright_api` out of its description, so its page needs an app that
/// holds them at that version or newer.
pub const LIBRARIES: [&str; 1] = ["portwright_api"];

/// The manifest's name, at the top of the folder.
pub const MANIFEST: &str = "manifest.json";

/// The app's WebAssembly at most, compressed with brotli: what a first visit downloads. Three times the app of
/// December 2026: it stops a build that took in something by accident, not one that grew by its features.
pub const BROTLI_MAX: Bytes<u64> = Bytes::new(32 * 1024 * 1024);

/// The start page of the app in the folder, at the address `/run/` of its site. The address `/` is the website's.
pub const START_PAGE: &str = "run/index.html";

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
    /// The version of each of [LIBRARIES] in the app; one that is not known is left out.
    pub libraries: BTreeMap<String, String>,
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
    /// Its SHA-256 in hex.
    pub sha256: String,
    /// The file beside it with `.gz` at its end, level 9; none where it would not be smaller.
    pub gzip: Option<Packed>,
    /// The file beside it with `.br` at its end, quality 11; none where it would not be smaller.
    pub brotli: Option<Packed>,
}

/// A compressed file beside its original, for a server that sends it instead.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Packed {
    /// Its size in bytes.
    pub bytes: u64,
    /// Its SHA-256 in hex.
    pub sha256: String,
}

/// The folder of the app itself, of version `version`: its files never change once published.
#[must_use]
pub fn app_folder(version: &str) -> String {
    format!("app/{version}")
}

/// Writes the file `path` under `out`, with its compressed files beside it where it `packs`; its line in the manifest.
///
/// # Errors
///
/// [Error::File] for a file that cannot be written.
pub fn write_entry(out: &Path, path: String, bytes: &[u8], packs: bool) -> Result<FileEntry, Error> {
    write_file(&out.join(&path), bytes)?;
    let [mut gz, mut br] = [None, None];
    if packs {
        let failed = |error| Error::File(out.join(&path), error);
        gz = packed_file(out, &format!("{path}.gz"), &gzip(bytes).map_err(failed)?, bytes)?;
        br = packed_file(out, &format!("{path}.br"), &brotli(bytes).map_err(failed)?, bytes)?;
    }
    Ok(FileEntry {
        path,
        bytes: bytes.len() as u64,
        sha256: sha256(bytes),
        gzip: gz,
        brotli: br,
    })
}

/// Writes the folder at `out` around the app's `module` and `wasm`; its manifest. `out` must be empty or new.
///
/// Each file of the app's own folder gets its compressed files beside it. The start pages get none: they move from
/// version to version, and a server that prefers the compressed file would need all of them to change at once.
///
/// # Errors
///
/// [Error::File] for a file that cannot be written.
pub fn write(out: &Path, version: &str, libraries: BTreeMap<String, String>, module: &[u8], wasm: &[u8]) -> Result<Manifest, Error> {
    let app = app_folder(version);
    let icon = format!("{app}/icon.png");
    let index = INDEX.replace("{app}", &format!("{app}/scopewright.js")).replace("{icon}", &icon);
    let mut files = vec![
        (format!("{app}/scopewright.js"), module.to_vec()),
        (format!("{app}/scopewright_bg.wasm"), wasm.to_vec()),
        (START_PAGE.to_owned(), index.into_bytes()),
        (icon, ICON.to_vec()),
    ];
    for api in API_PATHS {
        let module = format!("export {{ default }} from \"../../{app}/scopewright.js\";\n");
        files.push((format!("ui/{api}/scopewright.js"), module.into_bytes()));
    }
    files.sort();
    let mut entries = Vec::with_capacity(files.len());
    for (path, bytes) in files {
        let packs = path.starts_with(&app);
        entries.push(write_entry(out, path, &bytes, packs)?);
    }
    let apis = API_PATHS.map(str::to_owned).to_vec();
    let manifest = Manifest { version: version.to_owned(), apis, libraries, files: entries };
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

/// Writes `packed` at `path` in `out` where it is smaller than its `original`.
fn packed_file(out: &Path, path: &str, packed: &[u8], original: &[u8]) -> Result<Option<Packed>, Error> {
    if packed.len() >= original.len() {
        return Ok(None);
    }
    write_file(&out.join(path), packed)?;
    Ok(Some(Packed { bytes: packed.len() as u64, sha256: sha256(packed) }))
}

/// The SHA-256 of `bytes` in hex.
#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").expect("a string takes every write");
    }
    hex
}

/// `bytes` compressed with gzip, the same in every run: no name and no time is in it.
///
/// # Errors
///
/// None in practice: it writes to memory.
pub fn gzip(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut out = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    out.write_all(bytes)?;
    out.finish()
}

/// `bytes` compressed with brotli.
fn brotli(mut bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let params = brotli::enc::BrotliEncoderParams { quality: 11, lgwin: 24, ..Default::default() };
    let mut out = Vec::new();
    brotli::BrotliCompress(&mut bytes, &mut out, &params)?;
    Ok(out)
}
