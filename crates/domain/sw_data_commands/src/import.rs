//! `data.preview_import` and `data.import`: a text taken into the caller's project as a table (DATA-6) or a file as it is
//! (DATA-2), and the imports of the app's own windows (DATA-15).
//!
//! What they do is [sw_imports]'s. Here is who calls, on which project, and which file they may name. A call is read by the
//! app's own reader alone: a program the person allowed gets a file only where they chose it in the window.

use crate::Commands;
use crate::data_shown;
use crate::process::Process;
use crate::state::Session;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, ActorKind};
use sw_capture::eventfull_store::Store;
use sw_data::disk::Weighs;
use sw_data::import::FileBytes as _;
use sw_data::tables::Maker;
use sw_data_api::{CsvChoicesOwned, DataError, ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned};
use sw_data_jobs::{TRIES_MAX, TRIES_OF_ONE_MAX, TRIES_OF_OTHERS_MAX, caller_of};
use sw_imports::{FoundFile, ImportHost, Imports, NewFile, NewText, NotBegun, SourceFile};
use sw_session_api::{ChangeKind, JobId, OpenedFile};
use sw_session_host::Tasks;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_step_tries::Caller;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

/// A session, as an import made in it sees it.
pub(crate) struct InSession {
    process: Arc<Process>,
    session: Arc<Session>,
    /// The place of the command that began it, taken as long as its work runs; `None` for a window of the app.
    _place: Option<Taken>,
    /// The person let it have the room to keep, once that is known.
    may_fill: AtomicBool,
}

impl InSession {
    /// `session` of `process` for work that has its place elsewhere, or needs none.
    pub(crate) fn new(process: &Arc<Process>, session: Arc<Session>) -> Self {
        Self {
            process: Arc::clone(process),
            session,
            _place: None,
            may_fill: AtomicBool::new(false),
        }
    }

    /// The session.
    pub(crate) fn session(&self) -> &Arc<Session> {
        &self.session
    }
}

/// The places of the imports, the previews and the tables of tracks that commands began: there are only so many at once. The
/// shares are those of the tries of steps.
#[derive(Default)]
pub(crate) struct Places(Mutex<Vec<(u64, Caller)>>);

/// A place in [Places], free again once this is dropped.
struct Taken {
    places: Arc<Places>,
    number: u64,
}

impl Places {
    /// A place for `caller`; `None` where its share, or that of all, is taken.
    fn take(self: &Arc<Self>, caller: Caller) -> Option<Taken> {
        let mut all = locked(&self.0);
        let own = all.iter().filter(|(_, one)| one.shares_with(caller)).count();
        let others = all.iter().filter(|(_, one)| !one.is_person).count();
        let is_share_full = own >= TRIES_OF_ONE_MAX || others >= TRIES_OF_OTHERS_MAX;
        if all.len() >= TRIES_MAX || (!caller.is_person && is_share_full) {
            return None;
        }
        let number = all.iter().map(|(number, _)| *number).max().map_or(0, |last| last.saturating_add(1));
        all.push((number, caller));
        Some(Taken { places: Arc::clone(self), number })
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        locked(&self.places.0).retain(|(number, _)| *number != self.number);
    }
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
        let by = crate::data_tables::writes_as(&self.session, actor, kind);
        Maker { by, record: sw_capture::run_record() }
    }

    fn goes_on(&self, actor: ActorId) -> bool {
        self.process.actors.goes_on(actor)
    }

    fn room(&self) -> Option<Bytes<u64>> {
        let keep = locked(&self.process.settings).settings_of(self.session.id).data.keep_free;
        let keep = if self.may_fill.load(Ordering::Relaxed) {
            Bytes::new(0)
        } else {
            keep
        };
        let free = crate::data_tables::free(&self.session)?;
        Some(Bytes::new(free.get().saturating_sub(keep.get())))
    }

    fn weighs(&self, size: Bytes<u64>) -> Weighs {
        let data = locked(&self.process.settings).settings_of(self.session.id).data;
        Weighs {
            size,
            free: crate::data_tables::free(&self.session),
            ask_above: data.ask_above,
            keep_free: data.keep_free,
        }
    }

    fn let_fill(&self) {
        self.may_fill.store(true, Ordering::Relaxed);
    }

    fn take_sound(&self, actor: ActorId, sound: FoundFile) -> Result<OpenedFile, String> {
        let FoundFile { file, read_as, looked } = sound;
        let who = self.session.who_is(actor);
        crate::sound::take_in(&self.process, (&self.session, who), (file, read_as, looked))
    }

    fn listed(&self, path: &str) {
        crate::data_tables::changed(&self.session, path);
    }

    fn note(&self, what: ChangeKind) {
        self.session.note(what);
    }
}

/// The session the caller of `cx` is on, as an import or a table made from a track sees it, and who that is. A place is taken for it.
pub(crate) fn host(process: &Arc<Process>, cx: &CallContext) -> Result<(Arc<InSession>, ActorId), Error> {
    let session = process.session(cx)?;
    let me = process.actors.me(connection(cx)).map_err(|unknown| Error::denied(unknown.to_string()))?;
    let place = process.imports_running.take(caller_of(&process.actors, &me));
    let place = place.ok_or_else(|| Error::unavailable("too many imports and tables are being made: ask again once one ended"))?;
    let host = InSession {
        process: Arc::clone(process),
        session,
        _place: Some(place),
        may_fill: AtomicBool::new(false),
    };
    Ok((Arc::new(host), me.id))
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

/// The name of the work that opens a file, run through [Tasks::blocking].
#[cfg(not(target_arch = "wasm32"))]
const OPEN_TASK: &str = "sw-import-open";

#[cfg(not(target_arch = "wasm32"))]
async fn on_disk(process: &Process, cx: &CallContext, host: &dyn ImportHost, path: &str) -> Reply<SourceFile> {
    use sw_data_api::DiskError;
    use sw_session_api::SessionError;
    use sw_session_host::host::blocking;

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
    let opened = blocking(&**host.tasks(), OPEN_TASK, move || SourceFile::open(&file)).await?;
    opened.map_err(|error| {
        crate::marks::import_failed(&error);
        CallError::Api(DataError::Disk { why: DiskError::Io })
    })
}

/// The size of the file on disk that a call of `data.import` of `new` reads, `None` where it reads none that is found or allowed:
/// that is refused as the command runs. The error is a call that does not say what it reads.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn size(process: &Process, cx: &CallContext, new: Option<&serde_json::Value>) -> Result<Option<u64>, ()> {
    let from = new.and_then(|new| new.get("from")).ok_or(())?;
    let Some(path) = from.get("Disk").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    // for an agent on another PC the person is asked about the file as this runs, so the command gets it only later (AI-32)
    let file = crate::far_reads::meant(process, cx, (data_shown::IMPORTING, path))
        .or_else(|| crate::sound::named_file(process, cx, sw_paths::Folders::imports, path).ok());
    Ok(file.and_then(|file| std::fs::metadata(file).ok()).map(|meta| meta.len()))
}

/// A page reads no file by its path.
#[cfg(target_arch = "wasm32")]
pub(crate) fn size(_process: &Process, _cx: &CallContext, _new: Option<&serde_json::Value>) -> Result<Option<u64>, ()> {
    Ok(None)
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
    let (host, me) = host(process, cx)?;
    let file = source(process, cx, &*host, from).await?;
    let host: Arc<dyn ImportHost> = host;
    let importer = locked(&process.importer).clone();
    // a caller that hangs up drops this, which ends the work
    let came = sw_imports::preview_text(&host, me, importer, (file, choices)).ended().await;
    came.map_err(|error| match sw_imports::data_error(&error) {
        Ok(error) => CallError::Api(error),
        Err(why) => Error::unavailable(why).into(),
    })
}

pub(crate) async fn import(process: &Arc<Process>, cx: &CallContext, mut new: NewImportOwned) -> Reply<JobId> {
    let (host, me) = host(process, cx)?;
    let choices = match core::mem::replace(&mut new.becomes, ImportAsOwned::Table(None)) {
        ImportAsOwned::Table(choices) => Some(choices),
        ImportAsOwned::File => None,
        ImportAsOwned::Unknown(_) => return Err(Error::unimplemented("this version cannot make that of a file").into()),
    };
    let from = core::mem::replace(&mut new.from, ImportFromOwned::Text(MaxLen::default()));
    let is_on_disk = matches!(from, ImportFromOwned::Disk(_));
    let file = source(process, cx, &*host, from).await?;
    let size = if is_on_disk { file.size() } else { Bytes::new(0) };
    let leave = data_shown::import_leave(process, cx, &host.session, (new.path.0.as_str(), new.replace, size)).await?;
    host.may_fill.store(leave.lets.fills, Ordering::Relaxed);
    let host: Arc<dyn ImportHost> = host;
    let Some(choices) = choices else {
        let new = NewFile::of(&host.store(), file, &new).map_err(CallError::Api)?.held_to(leave.over);
        return sw_imports::import_file(&host, me, new).map_err(|error| not_begun(&error).into());
    };
    let new = NewText::of(&host.store(), file, choices, &new).map_err(CallError::Api)?.held_to(leave.over);
    let importer = locked(&process.importer).clone();
    sw_imports::import_text(&host, me, importer, new).map_err(|error| not_begun(&error).into())
}

pub(crate) fn not_begun(error: &NotBegun) -> Error {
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
        let host = Arc::new(InSession::new(&self.process, self.shown()));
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

    /// Puts `opener` in the place of the system's programs for files, for a test.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_opener(&self, opener: impl Fn(&std::path::Path) -> std::io::Result<()> + Send + Sync + 'static) {
        *locked(&self.process.opener) = Arc::new(opener);
    }

    /// Has `free` tell the bytes free on the drive of a folder that data is taken out to, in the place of the system, for a test.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_drives(&self, free: impl Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync + 'static) {
        *locked(&self.process.drives) = Arc::new(free);
    }
}
