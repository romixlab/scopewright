//! Where an import is read: beside the app in a process of its own, or in place on the web.

use super::columns::columns_of;
use super::convert::choices_in;
#[cfg(any(target_arch = "wasm32", feature = "test-support"))]
use super::desk::Desk;
use super::error::{ImportError, nonsense};
use super::job::Import;
#[cfg(not(target_arch = "wasm32"))]
use super::lane::Lane;
use super::message::{AnswerOwned, RequestOwned, VERSION};
#[cfg(not(target_arch = "wasm32"))]
use super::module_error::process_error;
use super::module_error::{ModuleFault, ended, module_error};
#[cfg(not(target_arch = "wasm32"))]
use super::own::Own;
#[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
use super::played::{Played, Player};
use super::sink::TableSink;
use super::talk::{Talk, check_preview};
use super::wait::{Clock, Go, OwnReaders, Started, start};
use core::ops::ControlFlow;
use eventfull_dataset::Columns;
use std::io::Read;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
use sw_data_api::{CsvChoicesOwned, ImportPreviewOwned};
use sw_import_csv::{Choices, SAMPLE_BYTES_MAX};
use sw_modules::{ReaderModule, StartedBy};
use ww_api::prelude::*;
use ww_si::{Bytes, Millis};

/// How long a look at a file may get no further: five minutes. A module that always answers in time could go on so for hours.
/// A large file on a slow disk takes longer, but gets further all the time.
const STILL_MAX: Millis<u32> = Millis::new(300_000);

/// Who reads the text.
#[derive(Clone)]
enum By {
    /// This program; none where the app does not know its own place.
    #[cfg(not(target_arch = "wasm32"))]
    Program(Option<PathBuf>),
    /// This process, in place.
    #[cfg(any(target_arch = "wasm32", feature = "test-support"))]
    Here,
    #[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
    Player(Player),
}

/// Reads tables out of files and texts, each in a process of its own. What that process can still reach differs by system:
/// see [the module](super).
///
/// A process that says what nobody can read is faulty and ended at once. One exception: the link to the app's own readers passes
/// over a whole message of a kind it does not know, as a later link may have more kinds. A process that says nothing else is
/// ended as one that hangs, after its patience.
#[derive(Clone)]
pub struct Importer {
    by: By,
    /// How long a process or a module may take for one answer.
    pub(crate) patience: Millis<u32>,
    /// How long all modules together may take to say whether a file is theirs.
    pub(crate) offers_max: Millis<u32>,
    /// How long a look at a file may get no further, once its module runs.
    pub(crate) still_max: Millis<u32>,
    /// What `offers_max` and `still_max` are measured with.
    pub(crate) clock: Clock,
    /// For whom the programs of readers are started.
    started_by: StartedBy,
}

/// How the first bytes of a text read as a table, asked of the program beside the app: [Importer::preview].
///
/// # Errors
///
/// Those of [Importer::preview].
pub fn preview(bytes: &[u8], is_whole: bool, choices: Option<CsvChoicesOwned>) -> Result<ImportPreviewOwned, ImportError> {
    Importer::beside_the_app().preview(bytes, is_whole, choices)
}

impl Importer {
    fn by(by: By) -> Self {
        Self {
            by,
            patience: sw_link::ANSWER_MAX,
            offers_max: sw_link::ANSWER_MAX,
            still_max: STILL_MAX,
            clock: Clock::default(),
            started_by: StartedBy::Other,
        }
    }

    /// With the worker's program in the folder of the app's own; on the web in place.
    pub fn beside_the_app() -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let by = By::Program(std::env::current_exe().ok().map(|app| app.with_file_name(sw_link::WORKER_FILE)));
        #[cfg(target_arch = "wasm32")]
        let by = By::Here;
        Self::by(by)
    }

    /// With this worker's program.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(program: PathBuf) -> Self {
        Self::by(By::Program(Some(program)))
    }

    /// In place, as on the web.
    #[cfg(feature = "test-support")]
    pub fn in_place() -> Self {
        Self::by(By::Here)
    }

    /// With `player` on a thread instead of a process: [serve](super::serve) for a text, a module of readers over the pipes for
    /// a file, or one that misbehaves.
    #[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
    pub fn played_by(player: impl Fn(std::io::PipeReader, std::io::PipeWriter) + Send + Sync + 'static) -> Self {
        Self::by(By::Player(std::sync::Arc::new(player)))
    }

    /// The same, but the process may take `patience` for one answer.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn patience(self, patience: Millis<u32>) -> Self {
        Self { patience, ..self }
    }

    /// The same, but [offers](Self::offers) has `offers_max` for all modules together.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn offers_within(self, offers_max: Millis<u32>) -> Self {
        Self { offers_max, ..self }
    }

    /// The same, but a look may get no further for `still_max`.
    #[cfg(feature = "test-support")]
    #[must_use]
    pub fn still_within(self, still_max: Millis<u32>) -> Self {
        Self { still_max, ..self }
    }

    /// The same, but the time of [offers](Self::offers) for all modules, and that of a look that gets no further, are measured
    /// with `now`.
    #[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
    #[must_use]
    pub fn clock(self, now: impl Fn() -> std::time::Instant + Send + Sync + 'static) -> Self {
        Self { clock: Clock::by(now), ..self }
    }

    /// The same, for `started_by`: a program of readers that the person starts by hand has a place kept for it.
    #[must_use]
    pub fn started_by(self, started_by: StartedBy) -> Self {
        Self { started_by, ..self }
    }

    /// Starts `module` for one piece of work: the app's own in the worker's process, in place on the web, and a program in
    /// its own. Dropping it ends it.
    ///
    /// # Errors
    ///
    /// Why it did not start, or that `go` stopped it.
    pub(crate) fn open(&self, module: &ReaderModule, patience: Millis<u32>, go: Go<'_>) -> Result<Started, ImportError> {
        #[cfg(not(target_arch = "wasm32"))]
        if !module.is_program
            && let Some(own) = self.own(module, go)
        {
            return Ok(Started::Own(Box::new(own?)));
        }
        start(module, self.started_by, patience, go)
            .map_err(|error| ended(module, error))?
            .map(Started::Module)
            .map_err(|error| module_error(module, ModuleFault::Start(error)))
    }

    /// The app's own `module` in a process, with [patience](Self::patience) for its start; `None` where it runs in place.
    #[cfg(not(target_arch = "wasm32"))]
    fn own(&self, module: &ReaderModule, go: Go<'_>) -> Option<Result<Own, ImportError>> {
        let shape = module.shape();
        let started = match &self.by {
            By::Program(program) => match place(program.as_deref()) {
                Ok(program) => Own::start(program, shape, self.patience, go),
                Err(error) => return Some(Err(error)),
            },
            #[cfg(feature = "test-support")]
            By::Here => return None,
            #[cfg(feature = "test-support")]
            By::Player(player) => match Played::start(player) {
                Ok((played, from, to)) => {
                    let pipes = || sw_process::on_runtime(to, from);
                    Own::over((super::own::Process::Played(played), pipes), shape, self.patience, go)
                }
                Err(error) => return Some(Err(error)),
            },
        };
        Some(match started {
            Ok(own) => own.map_err(|error| process_error(module, error)),
            Err(waited) => Err(ended(module, waited)),
        })
    }

    /// Starts the app's own `module` so that a feed can be attached to it: in the worker's process, or in place.
    ///
    /// # Errors
    ///
    /// Why it did not start, or that `go` stopped it.
    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "a page has no process to start"))]
    pub(crate) fn open_own(&self, module: &ReaderModule, go: Go<'_>) -> Result<OwnReaders, ImportError> {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(own) = self.own(module, go) {
            return Ok(OwnReaders::Program(Box::new(own?)));
        }
        if go().is_break() {
            return Err(ImportError::Cancelled);
        }
        Ok(OwnReaders::Here(Box::new(sw_modules::own_readers())))
    }

    /// The reader of one text.
    fn talk(&self) -> Result<Talk, ImportError> {
        match &self.by {
            #[cfg(not(target_arch = "wasm32"))]
            By::Program(program) => Ok(Talk::Process(Lane::start(place(program.as_deref())?, self.patience)?)),
            #[cfg(any(target_arch = "wasm32", feature = "test-support"))]
            By::Here => Ok(Talk::Here(Desk::default())),
            #[cfg(all(not(target_arch = "wasm32"), feature = "test-support"))]
            By::Player(player) => {
                let (_, from, to) = Played::start(player)?;
                Ok(Talk::Process(Lane::over(None, (from, to), self.patience)?))
            }
        }
    }

    /// How a text reads as a table: `bytes` are its first, at most [SAMPLE_BYTES_MAX] of them and 65,536
    /// line ends are looked at. `is_whole` says that there are no more.
    ///
    /// Without `choices` they are guessed, each with its reason. Choices without columns have these guessed under the
    /// rest, with reasons for the columns alone. Lines count from 0.
    ///
    /// It waits for a process: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// [ImportError::Csv] for a text or choices that do not read, [ImportError::Columns] for corrected columns that make
    /// no table, which [Self::start] would refuse too, else what went wrong with the process.
    pub fn preview(&self, bytes: &[u8], is_whole: bool, choices: Option<CsvChoicesOwned>) -> Result<ImportPreviewOwned, ImportError> {
        self.preview_until((bytes, is_whole), choices, &|| ControlFlow::Continue(()))
    }

    /// As [Self::preview]; `go` is asked several times a second while it waits, and [ControlFlow::Break] stops it.
    ///
    /// # Errors
    ///
    /// Those of [Self::preview], and [ImportError::Cancelled].
    pub fn preview_until(
        &self,
        (bytes, is_whole): (&[u8], bool),
        choices: Option<CsvChoicesOwned>,
        go: &dyn Fn() -> ControlFlow<()>,
    ) -> Result<ImportPreviewOwned, ImportError> {
        if go().is_break() {
            return Err(ImportError::Cancelled);
        }
        if let Some(choices) = choices.as_ref().filter(|choices| !choices.columns.is_empty()) {
            table_of(choices)?;
        }
        let looked_at = bytes.get(..SAMPLE_BYTES_MAX).unwrap_or(bytes);
        let mut talk = self.talk()?;
        talk.ask(RequestOwned::Preview {
            contract: VERSION,
            bytes: MaxLen::new_unchecked(looked_at.to_vec()),
            is_whole: is_whole && looked_at.len() == bytes.len(),
            choices: choices.clone(),
        })?;
        let preview = previewed(&mut talk, go)?;
        check_preview(&preview, choices.as_ref())?;
        Ok(preview)
    }

    /// Begins to take a text in: `source` gives its bytes from the first, `len` is how many there are.
    ///
    /// Nothing is read yet, and `sink` is not touched before the process is ready. A source that ends early or goes on
    /// is a file that changed. One that sees another change, such as a newer date of the file, says it with an error
    /// of a read; it is read once more after its last byte.
    ///
    /// # Errors
    ///
    /// [ImportError::Csv] and [ImportError::Columns] for choices that make no table, [ImportError::Start].
    pub fn start<R: Read, S: TableSink>(
        &self,
        source: R,
        len: Bytes<u64>,
        choices: CsvChoicesOwned,
        sink: S,
    ) -> Result<Import<R, S>, ImportError> {
        let (read_as, columns) = table_of(&choices)?;
        let mut talk = self.talk()?;
        talk.ask(RequestOwned::Start { contract: VERSION, choices })?;
        Ok(Import::new(talk, (source, len), (read_as, columns), sink))
    }
}

/// Where the worker's program is.
#[cfg(not(target_arch = "wasm32"))]
fn place(program: Option<&Path>) -> Result<&Path, ImportError> {
    program.ok_or_else(|| ImportError::Start(std::io::Error::other("the app does not know where its own program is")))
}

/// `choices` as the reader has them, and the columns of the table they make.
fn table_of(choices: &CsvChoicesOwned) -> Result<(Choices, Columns), ImportError> {
    let read_as = choices_in(choices)?;
    let columns = columns_of(&read_as).map_err(ImportError::Columns)?;
    Ok((read_as, columns))
}

/// Waits for the preview that `talk` was asked for.
fn previewed(talk: &mut Talk, go: &dyn Fn() -> ControlFlow<()>) -> Result<ImportPreviewOwned, ImportError> {
    loop {
        if go().is_break() {
            return Err(ImportError::Cancelled);
        }
        match talk.hear()? {
            Some(AnswerOwned::Previewed { preview }) => return Ok(preview),
            Some(_) => return Err(nonsense("it answers a preview with something else")),
            None => {}
        }
    }
}
