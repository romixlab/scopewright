//! A file taken in as it is, byte for byte (DATA-2).

use crate::host::{ImportHost, NotBegun};
use crate::job::{Go, Outcome, begin};
use crate::running::Told;
use crate::source::SourceFile;
use eventfull_store::Store;
use futures_channel::oneshot::Receiver;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::files::FileWriter;
use sw_data::import::{FileBytes as _, FileChange, ImportError, Progress, SinkError};
use sw_data::seen::Mark;
use sw_data_api::{DataError, NewImportOwned, TableError};
use sw_import_csv::RowCount;
use sw_session_api::JobId;
use ww_si::Bytes;

/// The bytes read at once.
const PART: Bytes<u32> = Bytes::new(1 << 20);

/// A file to take in as it is.
#[derive(Debug)]
pub struct NewFile {
    store: Arc<Store>,
    file: SourceFile,
    path: String,
    replace: bool,
    seen: Option<Mark>,
}

impl NewFile {
    /// `file` as `new` puts it into `store`.
    ///
    /// # Errors
    ///
    /// A path where no file can lie, or one in use that `new` does not replace; a note or a condition, as a file has none.
    // TODO(DATA-2): keep the note of a file.
    pub fn of(store: &Arc<Store>, file: SourceFile, new: &NewImportOwned) -> Result<Self, DataError> {
        if !new.note.is_empty() || !new.conditions.is_empty() {
            return Err(DataError::Table { why: TableError::OtherKind });
        }
        let path = new.path.0.as_str().to_owned();
        // nothing is written yet: only whether it may
        FileWriter::begin(store, &path, new.replace)?;
        Ok(Self {
            store: Arc::clone(store),
            file,
            path,
            replace: new.replace,
            seen: None,
        })
    }

    /// The same, for the place of what was `seen` at its path alone.
    #[must_use]
    pub fn held_to(self, seen: Option<Mark>) -> Self {
        Self { seen, ..self }
    }

    /// Reads all of it into the project, as long as `go` says so.
    fn write(mut self, host: &dyn ImportHost, actor: ActorId, go: Go<'_>) -> Outcome {
        let refused = |why: DataError| ImportError::Sink(SinkError::Failed(Box::new(why)));
        let mut writer = FileWriter::begin(&self.store, &self.path, self.replace).map_err(refused)?;
        let of = self.file.size();
        let mut read = Bytes::new(0);
        while read < of {
            let len = u32::try_from(of.get() - read.get()).map_or(PART, |left| Bytes::new(left).min(PART));
            check(host, of, read, go)?;
            let part = self.file.bytes(read, len).map_err(ImportError::Source)?;
            if part.is_empty() {
                return Err(ImportError::Changed(FileChange::Short { expected: of, had: read }));
            }
            writer.write(&part).map_err(refused)?;
            read = writer.written();
        }
        self.file.unchanged().map_err(ImportError::Source)?;
        check(host, of, read, go)?;
        writer.finish(host.maker(actor).by, self.seen).map_err(refused)?;
        Ok(vec![self.path])
    }
}

/// Whether the rest of a file goes on after the bytes `read` of all its `of`: nobody stopped it, and the disk has room for it.
fn check(host: &dyn ImportHost, of: Bytes<u64>, read: Bytes<u64>, go: Go<'_>) -> Result<(), ImportError> {
    if go(Progress { read, of, rows: RowCount::new(0) }).is_break() {
        return Err(ImportError::Cancelled);
    }
    let needs = Bytes::new(of.get().saturating_sub(read.get()));
    match host.room().filter(|room| *room < needs) {
        Some(room) => Err(ImportError::Sink(SinkError::Full { needs, room })),
        None => Ok(()),
    }
}

/// Takes `new` in as a job of `actor`.
///
/// # Errors
///
/// [NotBegun]; what goes wrong later is in the job.
pub fn import_file(host: &Arc<dyn ImportHost>, actor: ActorId, new: NewFile) -> Result<JobId, NotBegun> {
    begin_file(host, (actor, Told::new()), new).map(|(job, _answer)| job)
}

/// Begins to take `new` in, and gives what it comes to.
pub(crate) fn begin_file(
    host: &Arc<dyn ImportHost>,
    (actor, told): (ActorId, Arc<Told>),
    new: NewFile,
) -> Result<(JobId, Receiver<Outcome>), NotBegun> {
    begin((host, &Arc::clone(&new.store)), actor, told, move |host, go| new.write(&**host, actor, go))
}
