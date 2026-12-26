//! A file the person picked, looked at and taken in by any reader they allowed (DATA-15).

use crate::host::{ImportHost, NotBegun};
use crate::job::{begin, sink};
use crate::running::{Running, Told, share};
use crate::source::SourceFile;
use crate::text::{NewText, begin_text, preview_text};
use core::fmt;
use core::ops::ControlFlow;
use eventfull_dataset_blocks::conditions;
use eventfull_reader_api::{FileHeadOwned, FileInfoOwned, HEAD_BYTES_MAX, PartOwned};
use eventfull_table_api::ConditionOwned;
use futures_channel::oneshot;
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{FileBytes, ImportError, Importer, Looked, Offered, Progress, ReadAs, ReaderId, Seen, SinkError};
use sw_data::tables::{Place, StoredAt};
use sw_data_api::{CsvChoicesOwned, DataError, ImportPreviewOwned, NewImportOwned};
use sw_modules::{ReaderModule, StartedBy};
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// The name of a look's work, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
const LOOK_TASK: &str = "sw-import-look";

/// The readers in use now.
type InUse = Arc<dyn Fn() -> Vec<ReaderModule> + Send + Sync>;

/// Takes in files the person picks, in one session.
///
/// It lets a program with the network read a file where the person chose that reader, so it is for the app's own windows
/// alone: never hand it to a command, an agent or a script.
#[derive(Clone)]
pub struct Imports {
    host: Arc<dyn ImportHost>,
    person: ActorId,
    importer: Importer,
    in_use: InUse,
}

/// Where a file the person picked is.
#[derive(Debug, Clone)]
pub enum From {
    /// On this PC.
    #[cfg(not(target_arch = "wasm32"))]
    Disk(PathBuf),
    /// In memory, as a browser gives it.
    Held(SourceFile),
}

/// A file that is open, with who may read it. A clone is the same open file.
#[derive(Clone)]
pub struct Picked {
    imports: Imports,
    file: SourceFile,
    offered: Offered,
    /// The project it was picked for.
    project: Arc<eventfull_store::Store>,
}

/// A table of a file to take in.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its place in what the look found.
    pub part: Index<Item, u32>,
    /// Its path in the project, under `data/`.
    pub path: String,
    /// All its conditions.
    pub conditions: Vec<ConditionOwned>,
}

/// What to take in of a file.
#[derive(Debug, Clone, PartialEq)]
pub struct TakeIn {
    /// What the person saw: this and nothing else is taken in.
    pub seen: Seen,
    /// The tables, at least one.
    pub parts: Vec<Part>,
    /// The note each of them gets.
    pub note: String,
    /// Whether each takes the place of what lies at its path.
    pub is_replacing: bool,
}

/// The app's own reader of a text with a table, whose file has a window of its own.
#[must_use]
pub fn csv_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::CSV.to_owned(),
    }
}

/// Why a text is not taken in.
#[derive(Debug)]
pub enum NotTaken {
    /// The import did not begin.
    NotBegun(NotBegun),
    /// Its path or a condition is refused.
    Refused(DataError),
}

impl fmt::Display for NotTaken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotBegun(why) => write!(f, "{why}"),
            Self::Refused(why) => write!(f, "{why}"),
        }
    }
}

impl core::error::Error for NotTaken {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::NotBegun(why) => Some(why),
            Self::Refused(_) => None,
        }
    }
}

impl Imports {
    /// The imports of `person` in the session of `host`, by the readers `in_use` gives each time.
    pub fn new(
        host: Arc<dyn ImportHost>,
        person: ActorId,
        importer: Importer,
        in_use: impl Fn() -> Vec<ReaderModule> + Send + Sync + 'static,
    ) -> Self {
        Self {
            host,
            person,
            importer: importer.started_by(StartedBy::Person),
            in_use: Arc::new(in_use),
        }
    }

    /// Opens the file the person picked and asks who may read it. No program with the network is given a byte of it.
    pub fn pick(&self, from: From) -> Running<Picked> {
        let imports = self.clone();
        self.away(move |go| {
            let file = match from {
                #[cfg(not(target_arch = "wasm32"))]
                From::Disk(path) => SourceFile::open(&path).map_err(ImportError::Source)?,
                From::Held(file) => file,
            };
            let most = u32::try_from(HEAD_BYTES_MAX).unwrap_or(u32::MAX);
            let head = FileHeadOwned {
                file: FileInfoOwned { name: file.name().to_owned(), size: file.size().get() },
                head: file.head(Bytes::new(most)).map_err(ImportError::Source)?,
            };
            let nothing = Progress {
                read: Bytes::new(0),
                of: Bytes::new(0),
                rows: sw_import_csv::RowCount::new(0),
            };
            let offered = imports.importer.offers(&(imports.in_use)(), &head, &|| go(nothing))?;
            let project = imports.host.store();
            Ok(Picked { imports, file, offered, project })
        })
    }

    /// Runs `work` on a thread, for a window that may close.
    fn away<T: Send + 'static>(
        &self,
        work: impl FnOnce(&dyn Fn(Progress) -> ControlFlow<()>) -> Result<T, ImportError> + Send + 'static,
    ) -> Running<T> {
        let (answers, answer) = oneshot::channel();
        let told = Told::new();
        let tells = Arc::clone(&told);
        let run = move || {
            let go = |progress| {
                tells.went_on(share(progress));
                if tells.stops() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            // a window gone meanwhile wants no answer
            answers.send(work(&go)).ok();
        };
        match self.host.tasks().blocking(LOOK_TASK, Box::new(run)) {
            Ok(()) => Running::look(told, answer),
            Err(error) => {
                let (answers, answer) = oneshot::channel();
                answers.send(Err(ImportError::Start(error))).ok();
                Running::look(told, answer)
            }
        }
    }
}

impl Picked {
    /// Who may read it.
    pub fn offered(&self) -> &Offered {
        &self.offered
    }

    /// The file.
    pub fn file(&self) -> &SourceFile {
        &self.file
    }

    /// The readers in use now, where `reader` is still what the person was told: a program that was given the network since
    /// would send the file away without their knowing.
    fn readers(&self, reader: &ReaderId) -> Result<Vec<ReaderModule>, ImportError> {
        let in_use = (self.imports.in_use)();
        let has_network = in_use.iter().any(|module| module.id == reader.module && module.is_program && module.has_network);
        let was_told = self.offered.readers.iter().any(|offer| offer.id == *reader && offer.has_network);
        if has_network && !was_told {
            let why = "its reader was given the network since it was opened: open the file again";
            return Err(ImportError::Source(io::Error::new(io::ErrorKind::PermissionDenied, why)));
        }
        Ok(in_use)
    }

    /// Looks at it as `read_as` says.
    pub fn look(&self, read_as: ReadAs) -> Running<Looked> {
        let (picked, mut file) = (self.clone(), self.file.clone());
        self.imports.away(move |go| {
            let in_use = picked.readers(&read_as.reader)?;
            picked.imports.importer.look_until(&in_use, &mut file, &read_as, go)
        })
    }

    /// How it reads as a text with a table, with `choices` or a guess. The app's own reader reads it.
    pub fn preview(&self, choices: Option<CsvChoicesOwned>) -> Running<ImportPreviewOwned> {
        let picked = self.clone();
        self.imports.away(move |_go| preview_text(&picked.imports.importer, &picked.file, choices))
    }

    /// Refuses to go on where another project is open than it was picked for.
    fn check_project(&self) -> Result<(), NotBegun> {
        let is_same = Arc::ptr_eq(&self.imports.host.store(), &self.project);
        is_same.then_some(()).ok_or(NotBegun::OtherProject)
    }

    /// Takes it in as a job, as a text with one table, read with `choices` and put where `new` says.
    ///
    /// # Errors
    ///
    /// [NotTaken]; what goes wrong later is in the answer.
    pub fn take_in_text(&self, choices: Option<CsvChoicesOwned>, new: &NewImportOwned) -> Result<Running<Vec<StoredAt>>, NotTaken> {
        self.check_project().map_err(NotTaken::NotBegun)?;
        let Imports { host, person, importer, .. } = &self.imports;
        let new = NewText::of(&self.project, self.file.clone(), choices, new).map_err(NotTaken::Refused)?;
        let told = Told::new();
        let begun = begin_text(host, (*person, Arc::clone(&told)), importer.clone(), new);
        let (_job, answer) = begun.map_err(NotTaken::NotBegun)?;
        Ok(Running::import(told, answer))
    }

    /// Takes tables of it in as a job. All of them are listed in one step, or none is.
    ///
    /// # Errors
    ///
    /// [NotBegun]; what goes wrong later is in the answer.
    pub fn take_in(&self, new: TakeIn) -> Result<Running<Vec<StoredAt>>, NotBegun> {
        let Imports { host, person, .. } = &self.imports;
        self.check_project()?;
        let (picked, person, told) = (self.clone(), *person, Told::new());
        let (_job, answer) = begin(host, person, Arc::clone(&told), move |host, go| {
            let TakeIn { seen, parts, note, is_replacing } = new;
            let in_use = picked.readers(&seen.read_as.reader)?;
            let places: Vec<_> = parts.iter().map(|part| part.part).collect();
            // it asks for a sink for each part, in the order of `places`
            let mut parts = parts.into_iter();
            let sink = |_: &PartOwned| {
                let part = parts.next().ok_or_else(|| SinkError::Failed("the reader gives a table nobody chose".into()))?;
                let place = Place {
                    path: part.path,
                    conditions: conditions(&part.conditions)?,
                    note: note.clone(),
                    replace: is_replacing,
                };
                Ok(sink(host, person, place))
            };
            let mut file = picked.file.clone();
            let imported = picked.imports.importer.read(&in_use, &mut file, &seen, &places, sink, go)?;
            Ok(imported.into_iter().map(|table| table.kept).collect())
        })?;
        Ok(Running::import(told, answer))
    }
}
