//! A text read as a table by the app's own reader: what `data.preview_import` and `data.import` do.

use crate::host::{ImportHost, NotBegun};
use crate::job::{Outcome, begin, sink};
use crate::running::{NOTHING, Running, Told, away};
use crate::source::SourceFile;
use core::ops::ControlFlow;
use eventfull_store::Store;
use futures_channel::oneshot::Receiver;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{FileBytes, ImportError, Importer};
use sw_data::seen::Mark;
use sw_data::tables::{Place, check_new, conditions};
use sw_data_api::{CsvChoicesOwned, DataError, ImportPreviewOwned, NewImportOwned};
use sw_import_csv::SAMPLE_BYTES_MAX;
use sw_session_api::JobId;
use ww_si::Bytes;

/// Begins to look how the text `file` reads as a table for `actor`, with `choices` or a guess. It ends early once `actor` is
/// stopped or leaves, or once nobody waits for it.
pub fn preview_text(
    host: &Arc<dyn ImportHost>,
    actor: ActorId,
    importer: Importer,
    (file, choices): (SourceFile, Option<CsvChoicesOwned>),
) -> Running<ImportPreviewOwned> {
    away(host, actor, move |go| read_so(&importer, &file, choices, &|| go(NOTHING)))
}

/// How the text `file` reads as a table, with `choices` or a guess, as long as `go` says so.
fn read_so(
    importer: &Importer,
    file: &SourceFile,
    choices: Option<CsvChoicesOwned>,
    go: &dyn Fn() -> ControlFlow<()>,
) -> Result<ImportPreviewOwned, ImportError> {
    let most = u32::try_from(SAMPLE_BYTES_MAX).unwrap_or(u32::MAX);
    let head = file.head(Bytes::new(most)).map_err(ImportError::Source)?;
    let is_whole = head.len() as u64 == file.size().get();
    importer.preview_until((&head, is_whole), choices, go)
}

/// A text to take in as a table.
pub struct NewText {
    /// The project it goes to.
    pub store: Arc<Store>,
    /// The text.
    pub file: SourceFile,
    /// How it is read; as [preview_text] guesses without any.
    pub choices: Option<CsvChoicesOwned>,
    /// Where the table goes.
    pub place: Place,
    /// What the person let it take the place of; `None` for one that asks nobody.
    pub seen: Option<Mark>,
}

impl NewText {
    /// The table that `new` makes of `file` in `store`, read with `choices`.
    ///
    /// # Errors
    ///
    /// A path where no table can lie, or one in use that `new` does not replace; a condition that is refused.
    pub fn of(store: &Arc<Store>, file: SourceFile, choices: Option<CsvChoicesOwned>, new: &NewImportOwned) -> Result<Self, DataError> {
        Ok(Self {
            store: Arc::clone(store),
            file,
            choices,
            place: place_of(store, new)?,
            seen: None,
        })
    }

    /// The same, for the place of what was `seen` at its path alone.
    #[must_use]
    pub fn held_to(self, seen: Option<Mark>) -> Self {
        Self { seen, ..self }
    }
}

/// Where in `store` the tables go that `new` makes.
///
/// # Errors
///
/// A path where no table can lie, or one in use that `new` does not replace; a condition that is refused.
pub(crate) fn place_of(store: &Arc<Store>, new: &NewImportOwned) -> Result<Place, DataError> {
    let path = new.path.0.as_str();
    check_new(store, path, new.replace)?;
    Ok(Place {
        path: path.to_owned(),
        conditions: conditions(&new.conditions)?,
        note: new.note.as_str().to_owned(),
        replace: new.replace,
    })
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
    let NewText { store, file, choices, place, seen } = new;
    begin((host, &Arc::clone(&store)), actor, told, move |host, go| {
        let choices = match choices {
            Some(choices) => choices,
            None => read_so(&importer, &file, None, &|| go(NOTHING))?.choices,
        };
        let sink = sink((host, &store), actor, file.name(), place).held_to(seen);
        let import = importer.start(file.reader(), file.size(), choices, sink)?;
        Ok(vec![import.run(go)?.kept.path])
    })
}
