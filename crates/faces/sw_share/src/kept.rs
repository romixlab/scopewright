//! The links that go on when the app starts again: each in a private file of the app's folder until it ends.
//!
//! A file holds the secret of its link and the key of its endpoint, so only the person's own user opens it. A process that
//! serves a kept link holds a lock beside its file; another one of the same person leaves that link alone.

use crate::secret::Secret;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use core::fmt;
use serde::{Deserialize, Serialize};
use std::fs::{File, TryLockError};
use std::io::{self, Error, Read as _};
use std::path::{Path, PathBuf};
use sw_paths::{make_private, open_own, write_private};
use zeroize::{Zeroize, Zeroizing};

/// Longest file read, in bytes.
const FILE_MAX: u64 = 16 << 10;
/// Most kept links taken up at a start.
pub(crate) const KEPT_MAX: usize = 16;
/// What a file is called after its name.
const EXTENSION: &str = "json";

/// What a kept link is made of again.
#[derive(Serialize, Deserialize)]
pub(crate) struct Kept {
    /// The key of its endpoint.
    key: String,
    secret: String,
    /// The project's file.
    pub(crate) project: PathBuf,
    pub(crate) title: String,
    /// The relay the link names.
    pub(crate) relay: Option<String>,
    /// The addresses the link names.
    pub(crate) addresses: Vec<core::net::SocketAddr>,
    /// The port its endpoint listened at.
    pub(crate) port: Option<u16>,
    /// When it ends, in seconds since 1970; none for one that lives until it is ended.
    pub(crate) ends: Option<u64>,
    /// How long it was to live, in seconds.
    pub(crate) life: Option<u32>,
    /// Whether its guests see each other (SHR-3); so in a file of before there was a choice.
    #[serde(default = "yes")]
    pub(crate) together: bool,
}

fn yes() -> bool {
    true
}

impl fmt::Debug for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kept").field("ends", &self.ends).finish_non_exhaustive()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.key.zeroize();
        self.secret.zeroize();
    }
}

impl Kept {
    /// A link of the endpoint with `key`, opened by `secret`, to `project`; the rest is the caller's to set.
    pub(crate) fn new((key, secret): (&[u8; 32], &Secret), project: PathBuf, title: String) -> Self {
        Self {
            key: STANDARD_NO_PAD.encode(key),
            secret: STANDARD_NO_PAD.encode(secret.bytes()),
            project,
            title,
            relay: None,
            addresses: Vec::new(),
            port: None,
            ends: None,
            life: None,
            together: true,
        }
    }

    /// The key and the secret; `None` for a file that was changed by hand.
    pub(crate) fn keys(&self) -> Option<(Zeroizing<[u8; 32]>, Secret)> {
        let key = Zeroizing::new(STANDARD_NO_PAD.decode(&self.key).ok()?);
        let secret = Zeroizing::new(STANDARD_NO_PAD.decode(&self.secret).ok()?);
        Some((Zeroizing::new(key.as_slice().try_into().ok()?), Secret::of(&secret)?))
    }
}

/// The file of a kept link, held by this process. It stays when the app exits and goes when the link ends.
#[derive(Debug)]
pub(crate) struct KeptFile {
    file: PathBuf,
    /// Held while this lives.
    _lock: File,
}

impl KeptFile {
    /// A new file in `folder`, named by random digits, for the link `kept`.
    pub(crate) fn write(folder: &Path, kept: &Kept) -> io::Result<Self> {
        make_private(folder)?;
        let mut name = [0; 16];
        getrandom::fill(&mut name).map_err(Error::other)?;
        let name: String = name.iter().map(|byte| format!("{byte:02x}")).collect();
        let file = folder.join(name).with_extension(EXTENSION);
        let lock = lock(&file)?.ok_or(io::ErrorKind::WouldBlock)?;
        let text = Zeroizing::new(serde_json::to_string(kept).map_err(Error::other)?);
        write_private(&file, &text)?;
        Ok(Self { file, _lock: lock })
    }

    /// The kept links in `folder` that no other process serves, at most [KEPT_MAX]. A file that does not read is left out.
    pub(crate) fn all(folder: &Path) -> Vec<(Self, Kept)> {
        let Ok(entries) = std::fs::read_dir(folder) else {
            return Vec::new();
        };
        let files = entries.filter_map(Result::ok).map(|entry| entry.path());
        let files = files.filter(|file| file.extension().is_some_and(|extension| extension == EXTENSION));
        files.filter_map(|file| Self::take(file).ok().flatten()).take(KEPT_MAX).collect()
    }

    /// The link that `file` keeps; `None` where another process serves it.
    fn take(file: PathBuf) -> io::Result<Option<(Self, Kept)>> {
        let Some(lock) = lock(&file)? else { return Ok(None) };
        let Some(kept) = Self::read(&file)? else { return Ok(None) };
        Ok(Some((Self { file, _lock: lock }, kept)))
    }

    /// Changes what the file keeps.
    pub(crate) fn change(&self, change: impl FnOnce(&mut Kept)) -> io::Result<()> {
        let mut kept = Self::read(&self.file)?.ok_or(io::ErrorKind::NotFound)?;
        change(&mut kept);
        let text = Zeroizing::new(serde_json::to_string(&kept).map_err(Error::other)?);
        write_private(&self.file, &text)
    }

    /// What `file` keeps; `None` where there is none of this person's.
    fn read(file: &Path) -> io::Result<Option<Kept>> {
        let Some(open) = open_own(file)? else { return Ok(None) };
        let mut text = Zeroizing::new(String::new());
        open.take(FILE_MAX).read_to_string(&mut text)?;
        serde_json::from_str(&text).map(Some).map_err(Error::other)
    }

    /// Removes the file: its link ended.
    pub(crate) fn remove(self) -> io::Result<()> {
        std::fs::remove_file(&self.file)?;
        std::fs::remove_file(lock_of(&self.file))
    }
}

/// Where the lock of `file` lies.
fn lock_of(file: &Path) -> PathBuf {
    file.with_extension("lock")
}

/// The lock of the kept link `file`; `None` while another process holds it.
fn lock(file: &Path) -> io::Result<Option<File>> {
    let lock = File::options().write(true).create(true).truncate(false).open(lock_of(file))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kept, KeptFile};
    use crate::secret::Secret;

    fn kept() -> Kept {
        let secret = Secret::of(&[9; 16]).expect("16 bytes");
        Kept::new((&[7; 32], &secret), "/projects/a.wwt".into(), "a".to_owned())
    }

    #[test]
    fn a_kept_link_reads_back_once_its_process_let_go_and_leaves_no_file_when_it_ends() {
        let root = tempfile::tempdir().expect("a folder");
        let folder = root.path().join("shares");
        let file = KeptFile::write(&folder, &kept()).expect("written");
        assert!(KeptFile::all(&folder).is_empty(), "another process serves it");
        drop(file);
        let (file, read) = KeptFile::all(&folder).pop().expect("kept");
        let (key, secret) = read.keys().expect("whole");
        assert_eq!((*key, secret.bytes()), ([7; 32], &[9; 16]));
        file.remove().expect("removed");
        assert_eq!(std::fs::read_dir(&folder).expect("there").count(), 0);
    }

    #[test]
    fn a_change_is_kept_and_a_file_of_before_reads_as_together() {
        let root = tempfile::tempdir().expect("a folder");
        let folder = root.path().join("shares");
        let file = KeptFile::write(&folder, &kept()).expect("written");
        file.change(|kept| kept.together = false).expect("changed");
        drop(file);
        let (file, read) = KeptFile::all(&folder).pop().expect("kept");
        assert!(!read.together && read.keys().is_some());
        let mut before: serde_json::Value = serde_json::to_value(kept()).expect("JSON");
        before.as_object_mut().expect("an object").remove("together").expect("there");
        let before: Kept = serde_json::from_value(before).expect("reads");
        assert!(before.together);
        file.remove().expect("removed");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_person_opens_a_kept_link() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("a folder");
        let folder = root.path().join("shares");
        let file = KeptFile::write(&folder, &kept()).expect("written");
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&folder), mode(&file.file)), (0o700, 0o600));
    }

    #[test]
    fn a_kept_link_prints_without_its_secret() {
        assert_eq!(format!("{:?}", kept()), "Kept { ends: None, .. }");
    }
}
