//! What is exported, opened: one source of data, given to a format as it takes it.

use crate::modules::{self, Pace};
use crate::{Chosen, OpenError, WriteError, table};
use eventfull_export_host::Source;
use eventfull_export_host::api::ShapeKind;
use std::path::{Path, PathBuf};
use sw_session_api::ExportRefused;

/// The data of an export, ready to be read once.
pub struct Opened {
    /// What it is called.
    title: String,
    source: Box<dyn Source>,
}

impl Opened {
    /// The data of `source`, called `title`.
    pub fn of(title: String, source: Box<dyn Source>) -> Self {
        Self { title, source }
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

    /// The same data as a table.
    pub(crate) fn table(self) -> Result<Self, OpenError> {
        Ok(Self { source: table::table(self.source)?, title: self.title })
    }

    /// The same data in a shape `format` takes: as it is, else as a table.
    pub(crate) fn fit(self, format: &Chosen) -> Result<Self, OpenError> {
        let shape = self.source.track().shape.kind();
        if shape.is_some_and(|shape| format.takes(shape)) {
            Ok(self)
        } else if format.takes(ShapeKind::Table) {
            self.table()
        } else {
            Err(OpenError::Refused(ExportRefused::WrongFormat))
        }
    }

    /// Its title and its sources, as a module is asked.
    pub(crate) fn parts(self) -> (String, [Box<dyn Source>; 1]) {
        (self.title, [self.source])
    }
}

/// An export that a format takes, ready to be written.
pub struct Ready {
    format: Chosen,
    title: String,
    sources: [Box<dyn Source>; 1],
    targets: Vec<PathBuf>,
}

/// What `format` writes `opened` to for a person who chose `path`: that file first, then those beside it.
///
/// # Errors
///
/// [WriteError] when the format does not take the data or its settings.
pub fn ready(opened: Opened, format: Chosen, path: &Path) -> Result<Ready, WriteError> {
    let (title, sources) = opened.fit(&format)?.parts();
    let targets = modules::targets(path, &format.check(&title, &sources)?);
    Ok(Ready { format, title, sources, targets })
}

impl Ready {
    /// The files it writes.
    pub fn targets(&self) -> &[PathBuf] {
        &self.targets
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
}
