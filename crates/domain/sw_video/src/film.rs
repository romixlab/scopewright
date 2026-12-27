//! The file of a film while it is made: each second of it is safe on the disk before the next one begins.

use eventfull_export_video::{Encoder, FilmSettings, Filmed, Sound, VideoError};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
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

/// A film being made, for the one thread that writes it. Dropped before [Film::end], its file is removed.
pub struct Film {
    encoder: Option<Encoder<Synced>>,
    path: PathBuf,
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
        let mut film = Self { encoder: None, path };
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
        Ok(self.encoder()?.frame(at, rgba)?)
    }

    /// Adds the next samples of `sound`: 48 kHz, left and right by turns.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused.
    pub fn sound(&mut self, sound: Sound, pcm: &[f32]) -> Result<(), FilmError> {
        Ok(self.encoder()?.sound(sound, pcm)?)
    }

    /// Ends the film at `end` and gives it its own name.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused; the part of the film on the disk is then kept, as it plays.
    pub fn end(mut self, end: Duration) -> Result<Filmed, FilmError> {
        let encoder = self.encoder.take().ok_or(FilmError::Film(VideoError::Damaged("it has ended")))?;
        let (filmed, file) = encoder.finish(end)?;
        file.0.sync_all()?;
        drop(file);
        std::fs::rename(part_of(&self.path), &self.path)?;
        Ok(filmed)
    }

    fn encoder(&mut self) -> Result<&mut Encoder<Synced>, FilmError> {
        self.encoder.as_mut().ok_or(FilmError::Film(VideoError::Damaged("it has ended")))
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        if self.encoder.take().is_some() {
            // a file that does not go is one the next start finds and finishes
            std::fs::remove_file(part_of(&self.path)).ok();
        }
    }
}
