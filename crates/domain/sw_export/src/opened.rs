//! What is exported, opened: one shape of data for each kind of [Writer].

use crate::{OpenError, Writer};
use core::ops::ControlFlow;
use eventfull_export_base::{
    Block, ExportError, HeadError, Options, Progress, SampleHead, Samples, SamplesTable, Source, SourceError, export, export_samples,
};
use std::path::Path;
use sw_can::log::{Frames, export_frames};
use sw_gpio::levels::{Levels, export_levels};
use sw_session_api::ExportRefused;

/// The data of an export, ready to be read once.
pub enum Opened {
    /// Rows of typed columns.
    Table(Box<dyn Source>),
    /// Samples at a rate; every format of tables writes them too.
    Samples(Box<dyn Samples>),
    /// The frames of CAN buses.
    Frames(Frames),
    /// The levels of pins.
    Levels(Levels),
}

/// Why an export left no file.
#[derive(Debug)]
pub enum WriteError {
    /// What was opened does not go with the writer, or does not fit a table.
    Open(OpenError),
    /// It was not read or not written, or stopped.
    Export(ExportError),
}

impl core::fmt::Display for WriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Open(e) => write!(f, "{e}"),
            Self::Export(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Open(e) => Some(e),
            Self::Export(e) => Some(e),
        }
    }
}

impl From<ExportError> for WriteError {
    fn from(error: ExportError) -> Self {
        Self::Export(error)
    }
}

impl From<HeadError> for WriteError {
    fn from(error: HeadError) -> Self {
        Self::Open(OpenError::Table(error))
    }
}

impl WriteError {
    /// The refusal of data and a writer that do not go together.
    pub(crate) const FORMAT: Self = Self::Open(OpenError::Refused(ExportRefused::WrongFormat));
}

/// Samples whose source is told only as it runs.
pub(crate) struct Boxed(pub(crate) Box<dyn Samples>);

impl Samples for Boxed {
    fn head(&self) -> &SampleHead {
        self.0.head()
    }

    fn next(&mut self) -> Result<Option<Block>, SourceError> {
        self.0.next()
    }
}

/// Writes `opened` through `writer`, as `options` word it, to the file at `path`, over one that is there. The file
/// appears whole at the end. `pace` is told the progress and stops the export with `Break`.
///
/// # Errors
///
/// [WriteError::Export] with [ExportError::Stopped] when `pace` stopped it; else what failed.
pub fn write(
    opened: Opened,
    writer: Writer,
    options: Options,
    path: &Path,
    pace: &(dyn Fn(Progress) -> ControlFlow<()> + Sync),
) -> Result<(), WriteError> {
    match (opened, writer) {
        (Opened::Table(mut table), Writer::Table(format)) => export(&mut *table, format, options, path, pace).map(|_| ())?,
        (Opened::Samples(samples), Writer::Table(format)) => {
            export(&mut SamplesTable::new(Boxed(samples))?, format, options, path, pace).map(|_| ())?;
        }
        (Opened::Samples(mut samples), Writer::Samples(format)) => export_samples(&mut *samples, format, path, pace).map(|_| ())?,
        (Opened::Frames(mut frames), Writer::Frames(format)) => export_frames(&mut frames, format, path, pace)?,
        (Opened::Levels(mut levels), Writer::Levels(format)) => export_levels(&mut levels, format, path, pace)?,
        _ => return Err(WriteError::FORMAT),
    }
    Ok(())
}
