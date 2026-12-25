//! Makes the folder: cargo builds the app for the browser, wasm-bindgen makes its module.

use crate::{BROTLI_MAX, Error, LIBRARIES, Manifest, site};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use wasm_bindgen_cli_support::Bindgen;
use ww_si::Bytes;

/// The target of the browser.
const TARGET: &str = "wasm32-unknown-unknown";

/// The cargo profile of the bundle: small before fast to build.
const PROFILE: &str = "web";

/// What is built of `sw_web`: the `cdylib` alone. With an `rlib` beside it cargo builds without LTO, and the linker then
/// drops the panels, which nothing calls by name.
const CRATE_TYPE: &str = "cdylib";

/// Builds the app of the workspace at `root` and writes its folder to `target/web` there, in place of an earlier one;
/// its manifest. The version is this crate's: the workspace has one.
///
/// # Errors
///
/// [Error]: the build, wasm-bindgen or a file failed, or the app grew over [BROTLI_MAX]. The folder is written then
/// too, to look at what grew.
pub fn pack(root: &Path) -> Result<Manifest, Error> {
    let wasm = build(root)?;
    let made = root.join("target").join("web-bindgen");
    let out = root.join("target").join("web");
    for folder in [&made, &out] {
        clear(folder)?;
    }
    bindgen(&wasm, &made)?;
    let (module, wasm) = (read(&made.join("scopewright.js"))?, read(&made.join("scopewright_bg.wasm"))?);
    let manifest = site::write(&out, env!("CARGO_PKG_VERSION"), locked(root)?, &module, &wasm)?;
    let size = largest(&manifest);
    if size > BROTLI_MAX {
        return Err(Error::TooLarge { size });
    }
    Ok(manifest)
}

/// The [libraries] of the workspace at `root`.
fn locked(root: &Path) -> Result<BTreeMap<String, String>, Error> {
    let lock = root.join("Cargo.lock");
    libraries(&std::fs::read_to_string(&lock).map_err(|error| Error::File(lock, error))?)
}

fn read(path: &Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(|error| Error::File(path.to_owned(), error))
}

/// The size of the largest file as a browser loads it.
fn largest(manifest: &Manifest) -> Bytes<u64> {
    let loaded = manifest.files.iter().map(|file| file.brotli.as_ref().map_or(file.bytes, |packed| packed.bytes));
    Bytes::new(loaded.max().unwrap_or_default())
}

/// The version of each of [LIBRARIES] in the lock file `lock`. One that is locked at more than one version is left out:
/// which of them the app shows a device's page with is not known.
///
/// # Errors
///
/// [`Error::Lock`] for a text that is no lock file.
pub fn libraries(lock: &str) -> Result<BTreeMap<String, String>, Error> {
    #[derive(Deserialize)]
    struct Lock {
        package: Vec<Package>,
    }
    #[derive(Deserialize)]
    struct Package {
        name: String,
        version: String,
    }
    let lock: Lock = toml::from_str(lock).map_err(Error::Lock)?;
    let locked = |name: &str| {
        let mut versions = lock.package.iter().filter(|package| package.name == name).map(|package| &package.version);
        let version = versions.next()?;
        versions.next().is_none().then(|| (name.to_owned(), version.clone()))
    };
    Ok(LIBRARIES.into_iter().filter_map(locked).collect())
}

/// Builds the app; where its WebAssembly lies.
fn build(root: &Path) -> Result<PathBuf, Error> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let status = Command::new(cargo)
        .current_dir(root)
        .args([
            "rustc",
            "--locked",
            "--package",
            "sw_web",
            "--lib",
            "--target",
            TARGET,
            "--profile",
            PROFILE,
            "--crate-type",
            CRATE_TYPE,
        ])
        .env("CARGO_ENCODED_RUSTFLAGS", rustflags(root))
        .status()
        .map_err(Error::Cargo)?;
    if !status.success() {
        return Err(Error::Build(status));
    }
    Ok(root.join("target").join(TARGET).join(PROFILE).join("sw_web.wasm"))
}

/// The flags that keep this PC's folders out of the bundle, so every PC makes the same bytes.
fn rustflags(root: &Path) -> String {
    let home = std::env::var_os("CARGO_HOME").map(PathBuf::from);
    let home = home.or_else(|| std::env::home_dir().map(|home| home.join(".cargo")));
    let mut flags = vec![format!("--remap-path-prefix={}=/scopewright", root.display())];
    flags.extend(home.map(|home| format!("--remap-path-prefix={}=/cargo", home.display())));
    flags.join("\u{1f}")
}

/// Makes the module of `wasm` in `out`, with the WebAssembly beside it.
fn bindgen(wasm: &Path, out: &Path) -> Result<(), Error> {
    let failed = |error| Error::Bindgen(Into::into(error));
    let mut bindgen = Bindgen::new();
    bindgen.web(true).map_err(failed)?;
    bindgen.input_path(wasm).out_name("scopewright").typescript(false);
    // A device's page calls the module without a word: it finds the WebAssembly beside itself.
    bindgen.omit_default_module_path(false);
    bindgen.remove_name_section(true).remove_producers_section(true);
    bindgen.generate(out).map_err(failed)
}

/// Removes the folder of an earlier run.
fn clear(folder: &Path) -> Result<(), Error> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(Error::File(folder.to_owned(), error)),
        _ => Ok(()),
    }
}
