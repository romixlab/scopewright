//! The release the pages offer: its signed manifest gives every version, file name, size and checksum on them.

use crate::html::escape;
use crate::source::read;
use crate::{Error, Problem};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;
use ve_release::manifest::{Bytes, Channel, Expect, Keys, Manifest, check};

/// The app's name in its manifests.
const APP: &str = "scopewright";

/// A package every release has.
const TARGET: &str = "x86_64-unknown-linux-gnu";

/// The target whose package the Windows installer lies beside. The manifest does not name the installer.
const WINDOWS: &str = "x86_64-pc-windows-msvc";

/// Reads the manifest of a stable release at `path`, whose signature lies beside it as `NAME.minisig`, and checks it
/// with the keys of the repository at `root`, as the app's updater does.
///
/// # Errors
///
/// [`Error::File`] for a file that cannot be read, [`Error::Release`] for a manifest that the updater would refuse.
pub fn read_release(root: &Path, path: &Path) -> Result<Manifest, Error> {
    let keys = root.join("deploy/release-keys");
    let key = |name: &str| read(&keys.join(name)).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let keys = Keys::new(&key("release.pub")?, &key("backup.pub")?).map_err(Error::Keys)?;
    let expect = Expect {
        app: APP,
        channel: Channel::Stable,
        serial_seen: None,
        target: TARGET,
        download_max: Bytes(u64::MAX),
        now: SystemTime::now(),
    };
    let signature = read(&path.with_added_extension("minisig"))?;
    let verified = check(&read(path)?, &signature, &keys, &expect).map_err(|refused| Error::Release(path.to_owned(), refused))?;
    Ok(verified.manifest().clone())
}

/// Reads the manifest of the web build at `path`.
///
/// # Errors
///
/// [`Error::File`] for a file that cannot be read, [`Error::Web`] for one that is no such manifest.
pub fn read_web(path: &Path) -> Result<sw_web_cli::Manifest, Error> {
    serde_json::from_slice(&read(path)?).map_err(|error| Error::Web(path.to_owned(), error))
}

/// What the pages may say of `release`, by the name they use for it. All of it is safe in a page.
pub(crate) fn values(release: &Manifest) -> BTreeMap<String, String> {
    let mut values = BTreeMap::from([("version".to_owned(), release.version.to_string())]);
    if let Some(day) = release.published.as_deref().and_then(|at| at.split('T').next()) {
        values.insert("published".to_owned(), day_in_words(day));
    }
    for (target, package) in &release.targets {
        let (folder, file) = package.url.rsplit_once('/').unwrap_or_default();
        values.insert(format!("{target}.url"), package.url.clone());
        values.insert(format!("{target}.file"), file.to_owned());
        values.insert(format!("{target}.size"), megabytes(package.size));
        values.insert(format!("{target}.sha256"), package.sha256.to_string());
        if target == WINDOWS {
            let file = format!("Scopewright-{}-setup.exe", release.version);
            values.insert("installer.url".to_owned(), format!("{folder}/{file}"));
            values.insert("installer.file".to_owned(), file);
        }
    }
    values.into_iter().map(|(name, value)| (name, escape(&value))).collect()
}

/// Why the pages of the workspace's `version` cannot offer `release`.
pub(crate) fn mismatch(version: &str, release: &Manifest) -> Option<Problem> {
    (release.version.to_string() != version).then(|| {
        let what = format!(
            "the release is {} and these sources are {version}: build from the tag of the release",
            release.version
        );
        Problem::new("release", what)
    })
}

/// A size as the system's file list shows it: "72.0 MB".
fn megabytes(size: Bytes) -> String {
    format!("{:.1} MB", size.0 as f64 / 1e6)
}

/// A day such as `2026-12-25` as "25 December 2026"; a text that is no day stays as it is.
pub(crate) fn day_in_words(day: &str) -> String {
    day.parse::<jiff::civil::Date>()
        .map_or_else(|_| day.to_owned(), |day| day.strftime("%-d %B %Y").to_string())
}
