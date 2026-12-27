//! The files of the clips: their copies, and what the disk answers.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use sw_picture_api::video::{SavedSounds, VideoError};
use sw_session_host::calls::cut;
use wire_weaver::call::CallError;
use ww_si::Bytes;

/// Most names tried for the unfinished copy of a film: each that is there was left by a crash.
const PARTS_MAX: u32 = 16;

/// The answer to a file that the disk did not write or read; the log gets the system's reason, which names no file.
pub(super) fn refused_by_disk(error: &io::Error) -> CallError<VideoError> {
    let why = error.to_string();
    logweaver_marks::warn!(name: "video.file", "the file of a film was not written or read: {why}", why: str = cut(&why, 96));
    CallError::Api(match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => VideoError::DiskFull,
        _ => VideoError::NotWritten,
    })
}

/// The name of this PC.
#[cfg(unix)]
pub(super) fn pc() -> Option<String> {
    Some(rustix::system::uname().nodename().to_string_lossy().into_owned())
}

/// The name of this PC.
#[cfg(windows)]
pub(super) fn pc() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

/// A browser tells no name.
#[cfg(not(any(unix, windows)))]
pub(super) fn pc() -> Option<String> {
    None
}

/// The unfinished copy of a film beside its target, removed with this.
struct Part(PathBuf);

impl Part {
    /// A new file beside `to`.
    fn beside(to: &Path) -> io::Result<(Self, File)> {
        let name = to.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        for number in 0..PARTS_MAX {
            let mut part = OsString::from(".");
            part.push(name);
            part.push(format!(".{number}.part"));
            let part = to.with_file_name(part);
            match OpenOptions::new().write(true).create_new(true).open(&part) {
                Ok(file) => return Ok((Self(part), file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    /// Gives the whole copy the name `to`; a file that is there stays as it is.
    fn becomes(self, to: &Path) -> io::Result<()> {
        // takes the name first: a rename alone would replace a file that came meanwhile
        OpenOptions::new().write(true).create_new(true).open(to)?;
        std::fs::rename(&self.0, to).inspect_err(|_| {
            // the empty file is this copy's own
            std::fs::remove_file(to).ok();
        })
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        // once renamed there is none
        std::fs::remove_file(&self.0).ok();
    }
}

/// `error` as one of the disk.
fn of_disk(error: eventfull_export_video::VideoError) -> io::Error {
    match error {
        eventfull_export_video::VideoError::Io(error) => error,
        other => io::Error::other(other),
    }
}

/// Writes `film` with `sounds` to `copy`, and gives the bytes written.
fn write_sounds(film: &mut File, copy: &mut File, sounds: SavedSounds) -> io::Result<u64> {
    match sounds {
        SavedSounds::Mix => eventfull_export_video::copy_with_mix(film, copy).map_err(of_disk),
        _ => io::copy(film, copy),
    }
}

/// Copies the film `from` with `sounds` to the new file `to`, and gives its size.
pub(super) fn copied(from: &Path, to: &Path, sounds: SavedSounds) -> io::Result<Bytes<u64>> {
    if let Some(folder) = to.parent() {
        std::fs::create_dir_all(folder)?;
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let mut film = File::open(from)?;
    let (part, mut copy) = Part::beside(to)?;
    let bytes = write_sounds(&mut film, &mut copy, sounds)?;
    copy.sync_all()?;
    // Windows renames no file that is open
    drop(copy);
    part.becomes(to)?;
    Ok(Bytes::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::copied;
    use std::io::ErrorKind;
    use sw_picture_api::video::SavedSounds;

    #[test]
    fn a_copy_replaces_no_file_and_leaves_nothing_half_written() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let (from, to) = (folder.path().join("from.mp4"), folder.path().join("saved/to.mp4"));
        std::fs::write(&from, b"no film").expect("written");
        copied(&from, &to, SavedSounds::Mix).expect_err("the mix of what is no film");
        let saved = || std::fs::read_dir(folder.path().join("saved")).expect("the folder").count();
        assert_eq!(saved(), 0, "neither the copy nor a part of it");
        assert_eq!(copied(&from, &to, SavedSounds::All).expect("copied").get(), 7);
        let again = copied(&from, &to, SavedSounds::All).expect_err("it is there");
        assert_eq!((again.kind(), saved()), (ErrorKind::AlreadyExists, 1));
        assert_eq!(std::fs::read(&to).expect("the copy"), b"no film");
    }
}
