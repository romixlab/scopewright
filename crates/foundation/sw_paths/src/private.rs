//! Files of the app that only the person's user opens, each changed by one process at a time.

use core::time::Duration;
use std::fs::{File, Metadata, TryLockError};
use std::io::{self, Write as _};
use std::path::Path;
use std::time::Instant;

/// Time between two tries to get the turn.
const TURN_EVERY: Duration = Duration::from_millis(20);

/// Makes `folder`, and lets no other person into it.
///
/// # Errors
///
/// What the disk says.
pub fn make_private(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    std::fs::set_permissions(folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    Ok(())
}

/// Waits up to `wait_max` for the turn that the lock file `lock` gives, which ends when the answer is dropped.
///
/// Other processes of this person take turns too, so none writes over what another just changed. A folder that is not there
/// is made private; one that is stays as it is, so whoever has the turn can judge what lies in it ([open_own]) before
/// [write_private] or [make_private] closes it.
///
/// # Errors
///
/// [io::ErrorKind::TimedOut] where the turn does not come, else what the disk says.
pub fn take_turn(lock: &Path, wait_max: Duration) -> io::Result<File> {
    if let Some(folder) = lock.parent().filter(|folder| !folder.exists()) {
        make_private(folder)?;
    }
    turn(lock, wait_max)
}

/// `file`, open to read, where it and its folder belong to this person and no other one may write to them; `None` where
/// there is no file.
///
/// # Errors
///
/// [io::ErrorKind::PermissionDenied] where another person may have written it or it is no plain file, else what the disk
/// says.
pub fn open_own(file: &Path) -> io::Result<Option<File>> {
    // looked at before it is opened: a pipe would hold the reader
    let there = match std::fs::symlink_metadata(file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        found => found?,
    };
    let refuse = |why: &str| io::Error::new(io::ErrorKind::PermissionDenied, why);
    if !there.is_file() {
        return Err(refuse("it is no plain file"));
    }
    let folder = file.parent().ok_or_else(|| refuse("it is in no folder"))?;
    let open = File::open(file)?;
    if is_own(&open.metadata()?) && is_own(&std::fs::metadata(folder)?) {
        Ok(Some(open))
    } else {
        Err(refuse("other users of this PC may change it"))
    }
}

/// Whether what `of` is about belongs to this person and no other one may write to it. Windows keeps a person's folder to
/// them by itself.
#[cfg(unix)]
fn is_own(of: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    of.uid() == rustix::process::geteuid().as_raw() && of.mode() & 0o022 == 0
}

#[cfg(not(unix))]
fn is_own(_of: &Metadata) -> bool {
    true
}

/// Waits up to `wait_max` for the lock of the file `lock`, whose folder is there.
fn turn(lock: &Path, wait_max: Duration) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(lock)?;
    let begun = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if begun.elapsed() < wait_max => std::thread::sleep(TURN_EVERY),
            Err(TryLockError::WouldBlock) => return Err(io::Error::new(io::ErrorKind::TimedOut, "another process holds it")),
            Err(TryLockError::Error(error)) => return Err(error),
        }
    }
}

/// Writes `text` as `file`, whole or not at all, in a private folder and a file only this person opens. Whoever writes holds
/// the turn ([take_turn]).
///
/// # Errors
///
/// What the disk says; `file` is as it was then.
pub fn write_private(file: &Path, text: &str) -> io::Result<()> {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "no path of a file"));
    };
    make_private(folder)?;
    let new = folder.join(format!(".{}.{}.new", name.to_string_lossy(), std::process::id()));
    let written = write_new(&new, text).and_then(|()| std::fs::rename(&new, file));
    if written.is_err() {
        // the error of the write is the one to tell
        std::fs::remove_file(&new).ok();
    }
    written
}

/// Writes `text` to `file`, on the disk when this returns.
fn write_new(file: &Path, text: &str) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut open = options.open(file)?;
    open.write_all(text.as_bytes())?;
    open.sync_all()
}

#[cfg(test)]
mod tests {
    use super::{take_turn, write_private};
    use core::time::Duration;

    #[test]
    fn one_at_a_time_has_the_turn() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let lock = root.path().join("own").join("list.lock");
        let turn = take_turn(&lock, Duration::ZERO).expect("the first");
        let late = take_turn(&lock, Duration::ZERO).expect_err("taken");
        assert_eq!(late.kind(), std::io::ErrorKind::TimedOut, "it does not wait for ever");
        drop(turn);
        take_turn(&lock, Duration::ZERO).expect("free again");
    }

    #[test]
    fn a_text_takes_the_place_of_the_last_one_and_leaves_no_other_file() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let own = root.path().join("own");
        let file = own.join("list.txt");
        for text in ["a longer text", "short"] {
            write_private(&file, text).expect("written");
            assert_eq!(std::fs::read_to_string(&file).expect("there"), text);
        }
        assert_eq!(std::fs::read_dir(&own).expect("a folder").count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_turn_leaves_an_open_folder_as_it_is_to_be_judged() {
        use super::{make_private, open_own};
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("a scratch folder");
        let own = root.path().join("own");
        let file = own.join("list");
        drop(take_turn(&own.join("list.lock"), Duration::ZERO).expect("free"));
        assert!(open_own(&file).expect("nothing wrong with none").is_none());
        write_private(&file, "text").expect("written");
        assert!(open_own(&file).expect("this person's").is_some());
        std::fs::set_permissions(&own, std::fs::Permissions::from_mode(0o770)).expect("set");
        drop(take_turn(&own.join("list.lock"), Duration::ZERO).expect("free"));
        let refused = open_own(&file).expect_err("others may put a file there");
        assert_eq!(refused.kind(), std::io::ErrorKind::PermissionDenied);
        make_private(&own).expect("closed");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o620)).expect("set");
        open_own(&file).expect_err("others may write it");
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_for_this_person_alone() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().expect("a scratch folder");
        let file = root.path().join("own").join("list.txt");
        write_private(&file, "text").expect("written");
        let mode = |path: &std::path::Path| std::fs::metadata(path).expect("there").permissions().mode() & 0o777;
        assert_eq!((mode(&root.path().join("own")), mode(&file)), (0o700, 0o600));
    }
}
