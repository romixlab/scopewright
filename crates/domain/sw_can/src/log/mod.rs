//! The frames of CAN buses as a log of another program (CAN-3): what a format is given, and what it says of itself.
//!
//! [Frames] reads the lanes of one or more buses in pieces, merged by time, and [export_frames] carries them through a
//! [FrameFormat] to a file.

mod asc;
mod candump;
mod pcapng;

use crate::{FRAME_CRATE, FRAME_PATH};
use core::ops::ControlFlow;
use eventfull_export_base::{ExportError, Fact, FormatInfo, Loss, Output, Progress, TimeBase, to_file};
use std::path::Path;
use sw_capture::eventfull_store::StoreError;
use sw_capture::{CaptureError, Captures, LaneEntry, LanesReader, TickSpan, TrackId, item_type};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_api::shrink_wrap::Error as ReadError;
use ww_can_bus::RxFrameOwned;
use ww_tape::TrackDefOwned;

/// A frame of a log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// From its start of frame to its end on the bus, in ticks of [LogHead::time].
    pub span: TickSpan,
    /// Its bus, a place in [LogHead::buses].
    pub bus: usize,
    /// The frame as it was received.
    pub received: RxFrameOwned,
}

/// What a log holds. It is known before the first frame.
#[derive(Clone, Debug, PartialEq)]
pub struct LogHead {
    /// The log's name.
    pub title: String,
    /// The name of each bus, as its lane is called.
    pub buses: Vec<String>,
    /// What a tick of a frame is, and the date it counts from, where there is one.
    pub time: TimeBase,
    /// The span the frames are from.
    pub span: TickSpan,
    /// Whether a stretch of the span was not recorded on some bus.
    pub partial: bool,
    /// Where it is from.
    pub facts: Vec<Fact>,
}

/// What a caller says of a log; the lanes give the rest of its head.
#[derive(Clone, Debug, PartialEq)]
pub struct LogOrigin {
    /// [LogHead::title].
    pub title: String,
    /// [LogHead::buses], in the order of the tracks.
    pub buses: Vec<String>,
    /// [LogHead::time].
    pub time: TimeBase,
    /// [LogHead::facts].
    pub facts: Vec<Fact>,
}

/// A format logs are written in.
pub trait FrameFormat: Send + Sync {
    /// What it is called and good for.
    fn info(&self) -> &'static FormatInfo;

    /// What it does not hold exactly of a log with `head`, told before anything is written.
    fn losses(&self, head: &LogHead) -> Vec<Loss>;

    /// Begins a log to `out`.
    ///
    /// # Errors
    ///
    /// [ExportError] when the head does not fit the format or is not written.
    fn begin<'a>(&self, head: &'a LogHead, out: Box<dyn Output + 'a>) -> Result<Box<dyn FrameWriter + 'a>, ExportError>;
}

/// A log being written.
pub trait FrameWriter {
    /// Writes a frame. They come in order of their start.
    ///
    /// # Errors
    ///
    /// [ExportError] when it is not written.
    fn frame(&mut self, frame: &Frame) -> Result<(), ExportError>;

    /// Ends the log and flushes it.
    ///
    /// # Errors
    ///
    /// [ExportError] when the end is not written.
    fn finish(self: Box<Self>) -> Result<(), ExportError>;
}

/// Whether the items of a track are frames a log takes.
pub fn is_frames(def: &TrackDefOwned) -> bool {
    item_type(def) == Some((FRAME_CRATE, FRAME_PATH))
}

/// The frames of some buses, read in pieces.
#[derive(Debug)]
pub struct Frames {
    head: LogHead,
    lanes: LanesReader,
}

impl Frames {
    /// The frames of the lanes of `tracks` over `span` of session time, those that reach into it included; all they
    /// show for `None`.
    ///
    /// # Errors
    ///
    /// [CaptureError] when a lane does not read.
    pub fn open(captures: &Captures, tracks: &[TrackId], span: Option<TickSpan>, origin: LogOrigin) -> Result<Self, CaptureError> {
        let lanes = captures.lanes(tracks, span)?;
        let LogOrigin { title, buses, time, facts } = origin;
        let head = LogHead {
            title,
            buses,
            time,
            span: lanes.span(),
            partial: lanes.is_partial(),
            facts,
        };
        Ok(Self { head, lanes })
    }

    /// What the log holds.
    pub fn head(&self) -> &LogHead {
        &self.head
    }

    /// The next frame, in order of start; `None` at the end.
    ///
    /// # Errors
    ///
    /// [FramesError] when a part of a lane does not load, or an item is no frame.
    pub fn next_frame(&mut self) -> Result<Option<Frame>, FramesError> {
        while let Some((bus, entry)) = self.lanes.next_entry().map_err(FramesError::Store)? {
            // A log has only frames: that some are missing is in its head.
            let LaneEntry::Item(item) = entry else { continue };
            let received = RxFrameOwned::from_ww_bytes_owned(&item.payload).map_err(FramesError::Frame)?;
            return Ok(Some(Frame { span: item.span, bus, received }));
        }
        Ok(None)
    }
}

/// Why the frames of a bus were not read.
#[derive(Debug)]
pub enum FramesError {
    /// The store refused a read.
    Store(StoreError),
    /// An item of the lane is no frame this version knows.
    Frame(ReadError),
}

impl core::fmt::Display for FramesError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Store(e) => write!(f, "the frames were not read: {e}"),
            Self::Frame(e) => write!(f, "an item of the bus is no CAN frame: {e:?}"),
        }
    }
}

impl core::error::Error for FramesError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Store(e) => Some(e),
            Self::Frame(_) => None,
        }
    }
}

/// Writes `frames` as `format` to the file at `path`, over one that is there; the file appears whole at the end. `pace`
/// is called at each write to the disk and stops the export with `Break`.
///
/// # Errors
///
/// [ExportError::Stopped] when `pace` stopped it; else what failed.
pub fn export_frames(
    frames: &mut Frames,
    format: &dyn FrameFormat,
    path: &Path,
    pace: &(dyn Fn(Progress) -> ControlFlow<()> + Sync),
) -> Result<(), ExportError> {
    let head = frames.head.clone();
    to_file(path, pace, |out| {
        let mut writer = format.begin(&head, out)?;
        while let Some(frame) = frames.next_frame().map_err(|error| ExportError::Source(Box::new(error)))? {
            writer.frame(&frame)?;
        }
        writer.finish()
    })
}
