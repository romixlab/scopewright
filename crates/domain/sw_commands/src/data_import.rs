//! `data.preview_import` and `data.import`: a text taken into the caller's project as a table (DATA-6), and the imports of
//! the app's own windows (DATA-15).
//!
//! What they do is [sw_imports]'s. Here is who calls, on which project, and which file they may name. A call is read by the
//! app's own reader alone: a program the person allowed gets a file only where they chose it in the window.

use crate::Commands;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorKind};
use sw_capture::eventfull_store::Store;
use sw_data::tables::Maker;
use sw_data_api::{CsvChoicesOwned, DataError, ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned};
use sw_imports::{ImportHost, Imports, NewText, NotBegun, SourceFile};
use sw_session::{Doer, Editor};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::Tasks;
use sw_session_host::calls::connection;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The name of a preview's work, run through [Tasks::blocking].
const PREVIEW_TASK: &str = "sw-import-preview";

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

/// A session, as an import made in it sees it.
struct InSession {
    process: Arc<Process>,
    session: Arc<Session>,
}

impl ImportHost for InSession {
    fn work(&self) -> &sw_jobs::Work {
        &self.session.work
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.session.tasks
    }

    fn store(&self) -> Arc<Store> {
        Arc::clone(self.session.tapes().captures().store())
    }

    fn maker(&self, actor: ActorId) -> Maker {
        // one that left counts as a tool, as its acts do
        let kind = self.process.actors.get(actor).map_or(ActorKind::Tool, |info| info.kind);
        let name = self.session.kept_name(actor);
        let editor = Editor {
            actor,
            doer: Doer { name: &name, kind },
            now: self.session.clock.now(),
        };
        let by = self.session.change_tapes(|tapes| tapes.writes_as(editor));
        Maker { by, record: sw_capture::run_record() }
    }

    fn goes_on(&self, actor: ActorId) -> bool {
        self.process.actors.goes_on(actor)
    }

    fn room(&self) -> Option<Bytes<u64>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let keep = locked(&self.process.settings).settings_of(self.session.id).data.keep_free;
            let free = crate::disk::free(&self.session)?;
            Some(Bytes::new(free.get().saturating_sub(keep.get())))
        }
        #[cfg(target_arch = "wasm32")]
        None
    }

    fn listed(&self, path: &str) {
        crate::data_tables::changed(&self.session, path);
    }

    fn note(&self, what: ChangeKind) {
        self.session.note(what);
    }
}

/// The session the caller of `cx` is on, as an import sees it.
fn host(process: &Arc<Process>, cx: &CallContext) -> Result<Arc<dyn ImportHost>, Error> {
    let session = process.session(cx)?;
    Ok(Arc::new(InSession { process: Arc::clone(process), session }))
}

/// Who the caller of `cx` is.
fn caller(process: &Process, cx: &CallContext) -> Result<ActorId, Error> {
    let me = process.actors.me(connection(cx));
    me.map(|me| me.id).map_err(|unknown| Error::denied(unknown.to_string()))
}

/// Opens what the caller of `cx` names by `from`.
async fn source(process: &Process, cx: &CallContext, host: &dyn ImportHost, from: ImportFromOwned) -> Reply<SourceFile> {
    match from {
        ImportFromOwned::Text(text) => Ok(SourceFile::held("", text.as_bytes().into())),
        ImportFromOwned::Disk(path) => on_disk(process, cx, host, path.0.as_str()).await,
        // TODO(DATA-1): read a file the project keeps, once it can keep one.
        ImportFromOwned::Kept(_) => Err(Error::unimplemented("a project keeps no file as it is in this version").into()),
        ImportFromOwned::Unknown(_) => Err(Error::unimplemented("this version cannot import from there").into()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn on_disk(process: &Process, cx: &CallContext, host: &dyn ImportHost, path: &str) -> Reply<SourceFile> {
    use sw_data_api::DiskError;
    use sw_session_api::SessionError;

    let named = crate::sound::named_file(process, cx, sw_paths::Folders::imports, path);
    let file = named.map_err(|error| {
        error.map_api(|error| {
            let why = match error {
                SessionError::PathRefused => DiskError::Refused,
                SessionError::NotFound => DiskError::NotFound,
                _ => DiskError::Io,
            };
            DataError::Disk { why }
        })
    })?;
    let opened = blocking(&**host.tasks(), PREVIEW_TASK, move || SourceFile::open(&file)).await?;
    opened.map_err(|error| {
        crate::marks::import_failed(&error);
        CallError::Api(DataError::Disk { why: DiskError::Io })
    })
}

#[cfg(target_arch = "wasm32")]
#[expect(clippy::unused_async, reason = "the app on a PC waits for its disk here")]
async fn on_disk(_process: &Process, _cx: &CallContext, _host: &dyn ImportHost, _path: &str) -> Reply<SourceFile> {
    Err(Error::unavailable("a page reads no file by its path").into())
}

pub(crate) async fn preview(
    process: &Arc<Process>,
    cx: &CallContext,
    from: ImportFromOwned,
    choices: Option<CsvChoicesOwned>,
) -> Reply<ImportPreviewOwned> {
    let host = host(process, cx)?;
    let file = source(process, cx, &*host, from).await?;
    let importer = locked(&process.importer).clone();
    let read = move || sw_imports::preview_text(&importer, &file, choices);
    let came = blocking(&**host.tasks(), PREVIEW_TASK, read).await?;
    came.map_err(|error| match sw_imports::data_error(&error) {
        Ok(error) => CallError::Api(error),
        Err(why) => Error::unavailable(why).into(),
    })
}

pub(crate) async fn import(process: &Arc<Process>, cx: &CallContext, mut new: NewImportOwned) -> Reply<JobId> {
    let host = host(process, cx)?;
    let me = caller(process, cx)?;
    let choices = match core::mem::replace(&mut new.becomes, ImportAsOwned::Table(None)) {
        ImportAsOwned::Table(choices) => choices,
        // TODO(DATA-1): keep the file, once a project can.
        ImportAsOwned::File => {
            let why = "data.import: a project keeps no file as it is in this version. Take it in as a table";
            return Err(Error::unimplemented(why).into());
        }
        ImportAsOwned::Unknown(_) => return Err(Error::unimplemented("this version cannot make that of a file").into()),
    };
    let from = core::mem::replace(&mut new.from, ImportFromOwned::Text(MaxLen::default()));
    let file = source(process, cx, &*host, from).await?;
    let new = NewText::of(&host.store(), file, choices, &new).map_err(CallError::Api)?;
    let importer = locked(&process.importer).clone();
    sw_imports::import_text(&host, me, importer, new).map_err(|error| not_begun(&error).into())
}

fn not_begun(error: &NotBegun) -> Error {
    match error {
        NotBegun::Stopped => Error::denied(sw_actors::Refusal::Stopped.to_string()),
        NotBegun::Busy | NotBegun::OtherProject | NotBegun::Thread(_) => Error::unavailable(error.to_string()),
    }
}

impl Commands {
    /// The imports of the person at this handle's window, in the session it shows.
    ///
    /// Any reader they allowed may read a file there, also a program with the network: only for the app's own windows, never
    /// for a command, an agent or a script.
    ///
    /// # Errors
    ///
    /// This handle's caller is no person.
    pub fn imports(&self) -> Result<Imports, Error> {
        let me = self.process.actors.me(self.caller).map_err(|unknown| Error::denied(unknown.to_string()))?;
        if me.kind != ActorKind::Person {
            return Err(Error::denied("only the person imports a file in a window"));
        }
        let host = Arc::new(InSession { process: Arc::clone(&self.process), session: self.shown() });
        let (process, importer) = (Arc::clone(&self.process), locked(&self.process.importer).clone());
        Ok(Imports::new(host, me.id, importer, move || process.modules_in_use().readers))
    }

    /// What to pick with [Self::imports] for `file`, which the person chose in a dialog: on a page the bytes it holds under
    /// that name, which it then lets go of. `None` where it holds none.
    pub fn picked_file(&self, file: std::path::PathBuf) -> Option<sw_imports::From> {
        if let Some(files) = crate::page_files::of(&self.process) {
            let name = file.to_string_lossy();
            return files.take(&name).map(|bytes| sw_imports::From::Held(SourceFile::held(&name, bytes)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        return Some(sw_imports::From::Disk(file));
        #[cfg(target_arch = "wasm32")]
        None
    }

    /// Puts `importer` in the place of the program beside the app, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_importer(&self, importer: sw_data::import::Importer) {
        *locked(&self.process.importer) = importer;
    }
}
