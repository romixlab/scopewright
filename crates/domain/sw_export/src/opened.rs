//! What is exported, opened: one source of data, given to a format as it takes it.

use crate::modules::{self, Pace};
use crate::preview::losses;
use crate::{Chosen, OpenError, WriteError, table};
use core::ops::Range;
use eventfull_export_host::api::ShapeKind;
use eventfull_export_host::{ExportError, Output, Source};
use std::path::{Path, PathBuf};
use sw_session_api::ExportRefused;

/// Opens the runs of a lane, a source each: only a format that holds runs apart asks for them.
type Runs = Box<dyn FnOnce() -> Result<Sources, OpenError>>;
/// What a module is given, a track each.
pub(crate) type Sources = Vec<Box<dyn Source>>;

/// The data of an export, ready to be read once.
pub struct Opened {
    /// What it is called.
    title: String,
    source: Box<dyn Source>,
    /// The same data with its runs apart; `None` where it has no runs.
    runs: Option<Runs>,
    /// Which columns hold the fields of items.
    fields: Range<usize>,
}

impl Opened {
    /// The data of `source`, called `title`.
    pub fn of(title: String, source: Box<dyn Source>) -> Self {
        Self { title, source, runs: None, fields: 0..0 }
    }

    /// The same data, whose runs `runs` opens apart.
    pub(crate) fn with_runs(self, runs: impl FnOnce() -> Result<Sources, OpenError> + 'static) -> Self {
        Self { runs: Some(Box::new(runs)), ..self }
    }

    /// The same data, whose columns `fields` hold the fields of items.
    pub(crate) fn with_fields(self, fields: Range<usize>) -> Self {
        Self { fields, ..self }
    }

    /// The places of the columns that hold the fields of items, one after the other; empty for other data, and for items whose
    /// type is not known.
    pub fn fields(&self) -> Range<usize> {
        self.fields.clone()
    }

    /// What it is called.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Its source.
    pub fn source(&self) -> &dyn Source {
        &*self.source
    }

    /// Its source, to read it.
    pub fn source_mut(&mut self) -> &mut dyn Source {
        &mut *self.source
    }

    /// The same data as a table: a row per item, sample, frame, change or cell. Its runs are not apart any more.
    ///
    /// # Errors
    ///
    /// [OpenError] for samples or levels that make no table.
    pub fn table(self) -> Result<Self, OpenError> {
        let table = Self::of(self.title, table::table(self.source)?);
        Ok(table.with_fields(self.fields))
    }

    /// The same data in a shape `format` takes: as it is, else as a table; its runs apart only for a format that holds
    /// them so.
    pub(crate) fn fit(self, format: &Chosen) -> Result<Self, OpenError> {
        let shape = self.source.track().shape.kind();
        if let Some(shape) = shape.filter(|shape| format.takes(*shape)) {
            let runs = self.runs.filter(|_| format.takes_runs(shape));
            Ok(Self { runs, ..self })
        } else if format.takes(ShapeKind::Table) {
            self.table()
        } else {
            Err(OpenError::Refused(ExportRefused::WrongFormat))
        }
    }

    /// Its title and its sources, as a module is asked: a run each where it has its runs apart, else one.
    pub(crate) fn parts(self) -> Result<(String, Sources), OpenError> {
        let runs = self.runs.map_or_else(|| Ok(Vec::new()), |open| open())?;
        let sources = if runs.is_empty() { vec![self.source] } else { runs };
        Ok((self.title, sources))
    }
}

/// An export that a format takes, ready to be written.
pub struct Ready {
    format: Chosen,
    title: String,
    sources: Sources,
    targets: Vec<PathBuf>,
    losses: Vec<String>,
}

/// What `format` writes `opened` to for a person who chose `path`: that file first, then those beside it.
///
/// # Errors
///
/// [WriteError] when the format does not take the data or its settings.
pub fn ready(opened: Opened, format: Chosen, path: &Path) -> Result<Ready, WriteError> {
    let (title, sources) = opened.fit(&format)?.parts()?;
    let verdict = format.check(&title, &sources)?;
    let (targets, losses) = (modules::targets(path, &verdict), losses(&verdict, &sources));
    Ok(Ready { format, title, sources, targets, losses })
}

impl Ready {
    /// The files it writes.
    pub fn targets(&self) -> &[PathBuf] {
        &self.targets
    }

    /// What they do not hold exactly, a sentence each.
    pub fn losses(&self) -> &[String] {
        &self.losses
    }

    /// Writes them, over those of them that `replace` names. Any other file that is there ends the export, also one that
    /// came while it ran. The files appear whole at the end. `pace` is told the progress and stops
    /// the export with `Break`.
    ///
    /// # Errors
    ///
    /// [WriteError::Export] with [Stopped](eventfull_export_host::ExportError::Stopped) when `pace` stopped it,
    /// with [Exists](eventfull_export_host::ExportError::Exists) for a file that is there and not named; else what failed.
    pub fn write(mut self, replace: &[PathBuf], pace: Pace<'_>) -> Result<(), WriteError> {
        Ok(self.format.export(&self.title, &mut self.sources, (&self.targets, replace), pace)?)
    }

    /// Writes its one file to `output` in place of the disk, such as the standard output of a command. A format that goes
    /// back in its file seeks in `output`. `pace` is told the progress and stops the export with `Break`.
    ///
    /// # Errors
    ///
    /// As [Self::write]. [ExportError::Write] for an export of several files, which one output does not hold.
    pub fn write_to(mut self, output: &mut dyn Output, pace: Pace<'_>) -> Result<(), WriteError> {
        if self.targets.len() != 1 {
            let why = format!("the format writes {} files, and one output holds one", self.targets.len());
            return Err(ExportError::Write(std::io::Error::new(std::io::ErrorKind::InvalidInput, why)).into());
        }
        Ok(self.format.export_to(&self.title, &mut self.sources, output, pace)?)
    }
}
