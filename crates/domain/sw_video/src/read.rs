//! Frames of a clip that is ready, read out of its file.

use crate::{frames, sheet};
use std::path::PathBuf;
use sw_picture_api::video::{ClipFrameOwned, ClipInfoOwned, ClipTime, SheetOwned, SheetTimesOwned, VideoError};
use ww_si::Percent;

/// A clip to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipRead {
    /// Its film.
    pub file: PathBuf,
    /// What is known of it: its title heads the pictures, its stretches find a session time.
    pub info: ClipInfoOwned,
}

/// Reads frames of films. It waits for the disk and decodes, so it runs on a thread that serves no calls.
pub trait ClipReader: Send + Sync {
    /// The frame of `clip` at a time, at `scale` of its size.
    ///
    /// # Errors
    ///
    /// [VideoError::NoSuchTime] past the clip, [VideoError::NotWritten] when its file cannot be read.
    fn frame(&self, clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError>;

    /// The frames of `clip` at `times` on one picture `width` pixels wide.
    ///
    /// # Errors
    ///
    /// As [ClipReader::frame].
    fn sheet(&self, clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError>;
}

/// Reads the films on the disk.
#[derive(Debug, Clone, Copy, Default)]
pub struct FileReader;

impl ClipReader for FileReader {
    fn frame(&self, clip: &ClipRead, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrameOwned, VideoError> {
        frames::frame(clip, at, scale)
    }

    fn sheet(&self, clip: &ClipRead, times: &SheetTimesOwned, width: u16) -> Result<SheetOwned, VideoError> {
        sheet::sheet(clip, times, width)
    }
}
