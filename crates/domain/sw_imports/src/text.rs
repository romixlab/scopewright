//! A text read as a table by the app's own reader: what `data.preview_import` and `data.import` do.

use crate::host::{ImportHost, NotBegun};
use crate::job::{Outcome, begin, sink};
use crate::running::Told;
use crate::source::SourceFile;
use eventfull_store::Store;
use futures_channel::oneshot::Receiver;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{FileBytes, ImportError, Importer};
use sw_data::tables::{Place, check_new, conditions};
use sw_data_api::{CsvChoicesOwned, DataError, ImportPreviewOwned, NewImportOwned};
use sw_import_csv::SAMPLE_BYTES_MAX;
use sw_session_api::JobId;
use ww_si::Bytes;

/// How the text `file` reads as a table, with `choices` or a guess.
///
/// It waits for the disk and a process: never call it in a frame.
///
/// # Errors
///
/// [ImportError::Source], and those of [Importer::preview].
pub fn preview_text(importer: &Importer, file: &SourceFile, choices: Option<CsvChoicesOwned>) -> Result<ImportPreviewOwned, ImportError> {
    let most = u32::try_from(SAMPLE_BYTES_MAX).unwrap_or(u32::MAX);
    let head = file.head(Bytes::new(most)).map_err(ImportError::Source)?;
    let is_whole = head.len() as u64 == file.size().get();
    importer.preview(&head, is_whole, choices)
}

/// A text to take in as a table.
#[derive(Debug)]
pub struct NewText {
    /// The text.
    pub file: SourceFile,
    /// How it is read; as [preview_text] guesses without any.
    pub choices: Option<CsvChoicesOwned>,
    /// Where the table goes.
    pub place: Place,
}

impl NewText {
    /// The table that `new` makes of `file` in `store`, read with `choices`.
    ///
    /// # Errors
    ///
    /// A path where no table can lie, or one in use that `new` does not replace; a condition that is refused.
    pub fn of(store: &Store, file: SourceFile, choices: Option<CsvChoicesOwned>, new: &NewImportOwned) -> Result<Self, DataError> {
        let path = new.path.0.as_str();
        check_new(store, path, new.replace)?;
        let place = Place {
            path: path.to_owned(),
            conditions: conditions(&new.conditions)?,
            note: new.note.as_str().to_owned(),
            replace: new.replace,
        };
        Ok(Self { file, choices, place })
    }
}

/// Takes `new` in as a job of `actor`.
///
/// # Errors
///
/// [NotBegun]; what goes wrong later is in the job.
pub fn import_text(host: &Arc<dyn ImportHost>, actor: ActorId, importer: Importer, new: NewText) -> Result<JobId, NotBegun> {
    begin_text(host, (actor, Told::new()), importer, new).map(|(job, _answer)| job)
}

/// Begins to take `new` in, and gives what it comes to.
pub(crate) fn begin_text(
    host: &Arc<dyn ImportHost>,
    (actor, told): (ActorId, Arc<Told>),
    importer: Importer,
    new: NewText,
) -> Result<(JobId, Receiver<Outcome>), NotBegun> {
    let NewText { file, choices, place } = new;
    begin(host, actor, told, move |host, go| {
        let choices = match choices {
            Some(choices) => choices,
            None => preview_text(&importer, &file, None)?.choices,
        };
        let import = importer.start(file.reader(), file.size(), choices, sink(host, actor, place))?;
        Ok(vec![import.run(go)?.kept])
    })
}
