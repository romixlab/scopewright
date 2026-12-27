//! The file of a film while it is made: each second of it is safe on the disk before the next one begins.

use crate::limits::{HELD_AGE_MIN, RECOVER_AGE_MIN, RECOVERED_MAX};
use crate::names::{is_given, unused};
use eventfull_export_video::{Encoder, FilmSettings, Filmed, Sound, VideoError, repair};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use ww_si::Bytes;

/// What the name of a film ends in while it is made.
const PART: &str = "part.mp4";

/// Why a film is not made.
#[derive(Debug)]
pub enum FilmError {
    /// The folder or the file refused.
    File(std::io::Error),
    /// A film of that name is there.
    Taken,
    /// The encoder refused a frame or a sound, or its file failed.
    Film(VideoError),
}

impl core::fmt::Display for FilmError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::File(error) => write!(f, "the film's file: {error}"),
            Self::Taken => f.write_str("a film of that name is there"),
            Self::Film(error) => write!(f, "{error}"),
        }
    }
}

impl core::error::Error for FilmError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::File(error) => Some(error),
            Self::Taken => None,
            Self::Film(error) => Some(error),
        }
    }
}

impl From<std::io::Error> for FilmError {
    fn from(error: std::io::Error) -> Self {
        Self::File(error)
    }
}

impl From<VideoError> for FilmError {
    fn from(error: VideoError) -> Self {
        Self::Film(error)
    }
}

/// Where the film `path` is while it is made.
pub(crate) fn part_of(path: &Path) -> PathBuf {
    path.with_extension(PART)
}

/// A file whose flush reaches the disk: the encoder flushes once a second.
struct Synced(File);

impl Write for Synced {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.sync_data()
    }
}

impl Read for Synced {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(into)
    }
}

impl Seek for Synced {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

/// A film being made, for the one thread that writes it. Dropped before [Film::end], its file is removed, unless the disk
/// failed: what was written then stays, and [recover] finishes it at the next start.
pub struct Film {
    encoder: Option<Encoder<Synced>>,
    path: PathBuf,
    /// Whether the file stays when this is dropped.
    is_left: bool,
}

impl Film {
    /// Begins the film `path`; its folder is made where it is not there.
    ///
    /// # Errors
    ///
    /// [FilmError::Taken] where a film of that name is there or being made; else what refused.
    pub fn begin(path: PathBuf, settings: FilmSettings) -> Result<Self, FilmError> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if path.exists() {
            return Err(FilmError::Taken);
        }
        let file = OpenOptions::new().read(true).write(true).create_new(true).open(part_of(&path));
        let file = file.map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => FilmError::Taken,
            _ => FilmError::File(error),
        })?;
        // tells another app that this film is no leftover, however long it is paused; a disk without locks has the age alone
        file.try_lock().ok();
        let mut film = Self { encoder: None, path, is_left: false };
        film.encoder = Some(Encoder::new(Synced(file), settings)?);
        Ok(film)
    }

    /// The size of the file so far.
    pub fn bytes(&self) -> Bytes<u64> {
        Bytes::new(self.encoder.as_ref().map_or(0, Encoder::bytes))
    }

    /// Adds a frame that shows from `at` on, as RGBA rows without gaps.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused.
    pub fn frame(&mut self, at: Duration, rgba: &[u8]) -> Result<(), FilmError> {
        let done = self.encoder()?.frame(at, rgba);
        self.checked(done)
    }

    /// Adds the next samples of `sound`: 48 kHz, left and right by turns.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused.
    pub fn sound(&mut self, sound: Sound, pcm: &[f32]) -> Result<(), FilmError> {
        let done = self.encoder()?.sound(sound, pcm);
        self.checked(done)
    }

    /// Ends the film at `end` and gives it its own name.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused, or [FilmError::Taken] where a file of its name came meanwhile; the part of the
    /// film on the disk is then kept, as it plays.
    pub fn end(mut self, end: Duration) -> Result<Filmed, FilmError> {
        let encoder = self.encoder.take().ok_or(FilmError::Film(VideoError::Damaged("it has ended")))?;
        self.is_left = true;
        let (filmed, file) = encoder.finish(end)?;
        file.0.sync_all()?;
        drop(file);
        if self.path.exists() {
            return Err(FilmError::Taken);
        }
        std::fs::rename(part_of(&self.path), &self.path)?;
        Ok(filmed)
    }

    /// `done`, noting a disk that failed.
    fn checked(&mut self, done: Result<(), VideoError>) -> Result<(), FilmError> {
        self.is_left |= matches!(done, Err(VideoError::Io(_)));
        Ok(done?)
    }

    fn encoder(&mut self) -> Result<&mut Encoder<Synced>, FilmError> {
        self.encoder.as_mut().ok_or(FilmError::Film(VideoError::Damaged("it has ended")))
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        // the file is closed first: some systems remove no open one
        drop(self.encoder.take());
        if !self.is_left {
            // a file that does not go is one the next start finds and finishes
            std::fs::remove_file(part_of(&self.path)).ok();
        }
    }
}

/// Removes what a failed [Film] left of the film that was to be `path`, for one that is worth nothing in part. Call it once
/// that film is dropped: a part that is still being written stays.
pub fn discard(path: &Path) {
    let part = part_of(path);
    let Ok(file) = OpenOptions::new().write(true).open(&part) else {
        return;
    };
    let is_held = matches!(file.try_lock(), Err(TryLockError::WouldBlock));
    // closed first: some systems remove no open file
    drop(file);
    if !is_held {
        // one that does not go is one the next start finds and finishes
        std::fs::remove_file(&part).ok();
    }
}

/// Finishes what a [Film] whose disk failed left of the film that was to be `path`, once that film is dropped; whether it
/// plays now. Where it does not, [recover] looks at it again at the next start. It reads the whole file.
pub fn mend(path: &Path) -> bool {
    let part = part_of(path);
    let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&part) else {
        return false;
    };
    let is_whole = repair(&mut file).is_ok() && file.sync_all().is_ok();
    drop(file);
    is_whole && !path.exists() && std::fs::rename(&part, path).is_ok()
}

/// Finishes the films in `folder` that a crash cut off, at most `RECOVERED_MAX`, and names those that play now. One that
/// may still be written stays as it is, one without a whole second is removed. It reads whole files: not for a window's
/// thread.
pub fn recover(folder: &Path) -> Vec<PathBuf> {
    // a folder that is not there has no films
    let Ok(files) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = files
        .filter_map(Result::ok)
        .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|file| Some(file.file_name().to_str()?.strip_suffix(PART)?.strip_suffix('.')?.to_owned()))
        .collect();
    names.sort_unstable();
    names.iter().filter_map(|name| recovered(folder, name)).take(RECOVERED_MAX).collect()
}

/// Finishes the film `name` of `folder` that a crash cut off; its path, where it plays now.
fn recovered(folder: &Path, name: &str) -> Option<PathBuf> {
    let part = folder.join(format!("{name}.{PART}"));
    let mut file = OpenOptions::new().read(true).write(true).open(&part).ok()?;
    if !is_abandoned(&file) {
        return None;
    }
    let repaired = repair(&mut file);
    drop(file);
    match repaired {
        Ok(_) => {
            let is_free = |path: &Path| !path.exists() && (part_of(path) == part || !part_of(path).exists());
            let path = unused(folder, name, is_free)?;
            std::fs::rename(&part, &path).ok()?;
            Some(path)
        }
        // nothing of it plays; a file under another kind of name is somebody else's, and stays
        Err(VideoError::Damaged(_)) if is_given(name) => {
            // one that does not go is looked at again at the next start
            std::fs::remove_file(&part).ok();
            None
        }
        // it is looked at again at the next start
        Err(_) => None,
    }
}

/// Whether nobody writes `file` any more: no app holds it, and its last change is old enough. A disk without locks has the
/// age alone, so it has to be older there. A doubt says no. It is held from here on, so that of two apps that start together
/// one finishes it.
fn is_abandoned(file: &File) -> bool {
    let changed = file.metadata().and_then(|about| about.modified()).ok();
    let age = changed.and_then(|changed| SystemTime::now().duration_since(changed).ok());
    let age_min = match file.try_lock() {
        Ok(()) => HELD_AGE_MIN,
        Err(TryLockError::Error(_)) => RECOVER_AGE_MIN,
        Err(TryLockError::WouldBlock) => return false,
    };
    age.is_some_and(|age| age.as_secs() >= age_min.get())
}

#[cfg(test)]
mod tests {
    use super::{Film, part_of};
    use eventfull_export_video::{FilmSettings, Sounds, VideoError};

    #[test]
    fn what_was_written_stays_when_the_disk_fails() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let settings = FilmSettings { size: [64, 32], rate_max: 10, sounds: Sounds::None };
        for (name, error, stays) in [
            ("disk.mp4", VideoError::Io(std::io::ErrorKind::StorageFull.into()), true),
            ("order.mp4", VideoError::Order, false),
        ] {
            let path = folder.path().join(name);
            let mut film = Film::begin(path.clone(), settings).expect("it begins");
            assert!(film.checked(Err(error)).is_err());
            drop(film);
            assert_eq!(part_of(&path).exists(), stays, "{name}");
        }
    }
}
