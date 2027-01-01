//! A file the person picked, looked at and taken in by any reader they allowed (DATA-15).

use crate::host::{FoundFile, ImportHost, NotBegun};
use crate::job::{Go, begin, sink};
use crate::keep::{NewFile, begin_file};
use crate::running::{NOTHING, Running, Told, away};
use crate::source::SourceFile;
use crate::text::{NewText, begin_text, preview_text};
use core::fmt;
use eventfull_dataset_blocks::conditions;
use eventfull_reader_api::{FileHeadOwned, HEAD_BYTES_MAX, PartOwned};
use eventfull_table_api::ConditionOwned;
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::disk::Weighs;
use sw_data::import::{
    FileBytes, ImportError, Imported, Importer, Looked, Offered, ReadAs, ReaderId, Seen, SinkError, TableSink, file_info,
};
use sw_data::tables::{Place, StoreSink};
use sw_data_api::{CsvChoicesOwned, DataError, ImportPreviewOwned, NewImportOwned};
use sw_modules::{Kept, ReaderModule, StartedBy};
use sw_session_api::OpenedFile;
use ww_si::units::Item;
use ww_si::{Bytes, Index};

/// The readers in use now.
type InUse = Arc<dyn Fn() -> Vec<ReaderModule> + Send + Sync>;

/// The largest file a page takes in: 32 MiB. A page has one thread, so it answers nothing while it reads.
// TODO(DATA-6): read it in steps between the frames, without this limit.
#[cfg(target_arch = "wasm32")]
const PAGE_BYTES_MAX: Bytes<u64> = Bytes::new(32 << 20);

/// Refuses a file too large for a page.
#[cfg(target_arch = "wasm32")]
fn check_page(file: &SourceFile) -> Result<(), ImportError> {
    if file.size() <= PAGE_BYTES_MAX {
        return Ok(());
    }
    let why = "a page takes in files of up to 32 MiB: use the app on a PC for this one";
    Err(ImportError::Source(io::Error::new(io::ErrorKind::FileTooLarge, why)))
}

/// Takes in files the person picks, in one session.
///
/// It lets a program with the network read a file where the person chose that reader, so it is for the app's own windows
/// alone: never hand it to a command, an agent or a script.
#[derive(Clone)]
pub struct Imports {
    pub(crate) host: Arc<dyn ImportHost>,
    pub(crate) person: ActorId,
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

impl From {
    /// The size of the file, 0 where it cannot be read. It may wait for the disk.
    pub(crate) fn size(&self) -> Bytes<u64> {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Disk(path) => Bytes::new(std::fs::metadata(path).map_or(0, |meta| meta.len())),
            Self::Held(file) => file.size(),
        }
    }
}

impl From {
    /// It, open.
    pub(crate) fn opened(self) -> Result<SourceFile, ImportError> {
        let file = match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Disk(path) => SourceFile::open(&path).map_err(ImportError::Source)?,
            Self::Held(file) => file,
        };
        #[cfg(target_arch = "wasm32")]
        check_page(&file)?;
        Ok(file)
    }
}

/// A file that is open, with who may read it. A clone is the same open file.
#[derive(Clone)]
pub struct Picked {
    pub(crate) imports: Imports,
    pub(crate) file: SourceFile,
    pub(crate) offered: Offered,
    /// The project it was picked for.
    pub(crate) project: Arc<eventfull_store::Store>,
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

/// The app's own reader of sound files, of every format (FILE-23).
#[must_use]
pub fn sound_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::SOUND.to_owned(),
    }
}

/// The app's own reader of captures of network packets (NET-2).
#[must_use]
pub fn packets_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::PACKETS.to_owned(),
    }
}

/// The app's own reader of CAN logs (CAN-8).
#[must_use]
pub fn can_log_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::CAN_LOG.to_owned(),
    }
}

/// The app's own reader of MCAP files (FILE-28).
#[must_use]
pub fn mcap_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::MCAP.to_owned(),
    }
}

/// The app's own reader of VCD files (FILE-38).
#[must_use]
pub fn vcd_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::VCD.to_owned(),
    }
}

/// The app's own reader of FST files (FILE-40).
#[must_use]
pub fn fst_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::FST.to_owned(),
    }
}

/// The app's own reader of GHW files (FILE-40).
#[must_use]
pub fn ghw_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::GHW.to_owned(),
    }
}

/// The app's own reader of captures of sigrok and `PulseView` (FILE-39).
#[must_use]
pub fn sigrok_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::SIGROK.to_owned(),
    }
}

/// The app's own reader of what Saleae Logic 2 exports (FILE-39).
#[must_use]
pub fn saleae_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::SALEAE.to_owned(),
    }
}

/// The app's own reader of sound files without a header, whose settings say what they hold (FILE-23).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn raw_sound_reader() -> ReaderId {
    ReaderId {
        module: sw_readers::MODULE.to_owned(),
        reader: sw_readers::SOUND_RAW.to_owned(),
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
        self.opened(from, Self::offers)
    }

    /// Opens a file that is only to be [kept](Picked::keep): no reader is asked, so none is offered.
    pub fn pick_to_keep(&self, from: From) -> Running<Picked> {
        self.opened(from, |_, _, _| Ok(Offered { readers: Vec::new(), best: None, kept: Kept::Unknown }))
    }

    /// What the person is told before all of `files` are taken in. One that cannot be read counts nothing: it is named as it is
    /// opened.
    pub fn weigh(&self, files: Vec<From>) -> Running<Weighs> {
        let host = Arc::clone(&self.host);
        away(&self.host, self.person, move |_go| {
            let size = files.iter().fold(Bytes::new(0), |all: Bytes<u64>, file| all.saturating_add(file.size()));
            Ok(host.weighs(size))
        })
    }

    /// Lets what is taken in from now on through these imports have the room that is otherwise kept free: the person said so.
    pub fn let_fill(&self) {
        self.host.let_fill();
    }

    /// Who may read `file`, as its first bytes say.
    pub(crate) fn offers(&self, file: &SourceFile, go: Go<'_>) -> Result<Offered, ImportError> {
        let most = u32::try_from(HEAD_BYTES_MAX).unwrap_or(u32::MAX);
        let head = FileHeadOwned {
            file: file_info(file),
            head: file.head(Bytes::new(most)).map_err(ImportError::Source)?,
        };
        self.importer.offers(&(self.in_use)(), &head, &|| go(NOTHING))
    }

    /// Opens `from`, for the readers that `offers` gives.
    fn opened(
        &self,
        from: From,
        offers: impl FnOnce(&Self, &SourceFile, Go<'_>) -> Result<Offered, ImportError> + Send + 'static,
    ) -> Running<Picked> {
        let imports = self.clone();
        away(&self.host, self.person, move |go| imports.open_now((from, offers), go))
    }

    /// As [Self::opened], on the thread that calls.
    pub(crate) fn open_now(
        &self,
        (from, offers): (From, impl FnOnce(&Self, &SourceFile, Go<'_>) -> Result<Offered, ImportError>),
        go: Go<'_>,
    ) -> Result<Picked, ImportError> {
        let file = from.opened()?;
        let offered = offers(self, &file, go)?;
        Ok(Picked { imports: self.clone(), file, offered, project: self.host.store() })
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

    /// What the person is told before all of it is taken in.
    pub fn weigh(&self) -> Running<Weighs> {
        self.imports.weigh(vec![From::Held(self.file.clone())])
    }

    /// Lets it have the room that is otherwise kept free: the person said so.
    pub fn let_fill(&self) {
        self.imports.let_fill();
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
        let picked = self.clone();
        let Imports { host, person, .. } = &self.imports;
        away(host, *person, move |go| picked.look_now(&read_as, go))
    }

    /// Looks at it here, on a thread of the caller, as long as `go` says so.
    pub(crate) fn look_now(&self, read_as: &ReadAs, go: Go<'_>) -> Result<Looked, ImportError> {
        let in_use = self.readers(&read_as.reader)?;
        self.imports.importer.look_until(&in_use, &mut self.file.clone(), read_as, go)
    }

    /// How it reads as a text with a table, with `choices` or a guess. The app's own reader reads it.
    pub fn preview(&self, choices: Option<CsvChoicesOwned>) -> Running<ImportPreviewOwned> {
        let Imports { host, person, importer, .. } = &self.imports;
        preview_text(host, *person, importer.clone(), (self.file.clone(), choices))
    }

    /// Takes it in as a job, as a text with one table, read with `choices` and put where `new` says. The answer is the path of
    /// the table.
    ///
    /// # Errors
    ///
    /// [NotTaken]; what goes wrong later is in the answer.
    pub fn take_in_text(&self, choices: Option<CsvChoicesOwned>, new: &NewImportOwned) -> Result<Running<Vec<String>>, NotTaken> {
        let Imports { host, person, importer, .. } = &self.imports;
        let new = NewText::of(&self.project, self.file.clone(), choices, new).map_err(NotTaken::Refused)?;
        let told = Told::new();
        let begun = begin_text(host, (*person, Arc::clone(&told)), importer.clone(), new);
        let (_job, answer) = begun.map_err(NotTaken::NotBegun)?;
        Ok(Running::import(told, answer))
    }

    /// Takes it in as a job, byte for byte, and puts it where `new` says. The answer is its path.
    ///
    /// # Errors
    ///
    /// [NotTaken]; what goes wrong later is in the answer.
    pub fn keep(&self, new: &NewImportOwned) -> Result<Running<Vec<String>>, NotTaken> {
        let Imports { host, person, .. } = &self.imports;
        let new = NewFile::of(&self.project, self.file.clone(), new).map_err(NotTaken::Refused)?;
        let told = Told::new();
        let (_job, answer) = begin_file(host, (*person, Arc::clone(&told)), new).map_err(NotTaken::NotBegun)?;
        Ok(Running::import(told, answer))
    }

    /// Has the session read the sound in it onto a track of its own, as a reader `looked` at it as `read_as` says. The answer is
    /// the job that reads it.
    pub fn take_in_sound(&self, read_as: ReadAs, looked: Looked) -> Running<Result<OpenedFile, String>> {
        let Imports { host, person, .. } = &self.imports;
        let (picked, person) = (self.clone(), *person);
        away(host, person, move |_go| {
            let host = &picked.imports.host;
            if !Arc::ptr_eq(&host.store(), &picked.project) {
                return Ok(Err(NotBegun::OtherProject.to_string()));
            }
            Ok(host.take_sound(person, FoundFile { file: picked.file.clone(), read_as, looked }))
        })
    }

    /// Takes tables of it in as a job. All of them are listed in one step, or none is; the answer is their paths.
    ///
    /// # Errors
    ///
    /// [NotBegun]; what goes wrong later is in the answer.
    pub fn take_in(&self, new: TakeIn) -> Result<Running<Vec<String>>, NotBegun> {
        let Imports { host, person, .. } = &self.imports;
        let (picked, person, told) = (self.clone(), *person, Told::new());
        let (_job, answer) = begin((host, &self.project), person, Arc::clone(&told), move |host, go| {
            let imported = picked.read(new, host, |table: StoreSink| table, go)?;
            Ok(imported.into_iter().map(|table| table.kept.path).collect())
        })?;
        Ok(Running::import(told, answer))
    }

    /// Reads what `new` names of it into tables of its project, here on a thread of the caller, as long as `go` says so.
    /// `into` makes what each is written to.
    pub(crate) fn read<S: TableSink>(
        &self,
        new: TakeIn,
        host: &Arc<dyn ImportHost>,
        into: impl Fn(StoreSink) -> S,
        go: Go<'_>,
    ) -> Result<Vec<Imported<S::Kept>>, ImportError> {
        let TakeIn { seen, parts, note, is_replacing } = new;
        let in_use = self.readers(&seen.read_as.reader)?;
        let places: Vec<_> = parts.iter().map(|part| part.part).collect();
        // it asks for a sink for each part, in the order of `places`
        let mut parts = parts.into_iter();
        let table = |_: &PartOwned| {
            let part = parts.next().ok_or_else(|| SinkError::Failed("the reader gives a table nobody chose".into()))?;
            let place = Place {
                path: part.path,
                conditions: conditions(&part.conditions)?,
                note: note.clone(),
                replace: is_replacing,
            };
            Ok(into(sink((host, &self.project), self.imports.person, self.file.name(), place)))
        };
        let mut file = self.file.clone();
        self.imports.importer.read(&in_use, &mut file, &seen, &places, table, go)
    }
}
