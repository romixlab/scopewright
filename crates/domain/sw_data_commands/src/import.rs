//! `data.preview_import` and `data.import`: a text taken into the caller's project as a table (DATA-6) or a file as it is
//! (DATA-2), and the imports of the app's own windows (DATA-15).
//!
//! What they do is [sw_imports]'s. Here is who calls, on which project, and which file they may name. A call may name any
//! importer in use (FILE-26) but a program with the network: that one gets a file only where the person chose it in the window.

use crate::host::{DataHost, DataSession};
use crate::leaves;
use crate::running::Taken;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_api_types::{ActorId, ActorKind};
use sw_capture::eventfull_store::Store;
use sw_data::disk::Weighs;
use sw_data::import::{FileBytes as _, ImportError, Importer, ReadAs, ReaderId};
use sw_data::seen::Mark;
use sw_data::tables::Maker;
use sw_data_api::{
    CsvChoicesOwned, DataError, ImportAsOwned, ImportFromOwned, ImportPreviewOwned, ImporterError, ImporterMakes, NewImportOwned,
    StepRefOwned,
};
use sw_data_jobs::JobSession;
use sw_data_jobs::caller_of;
use sw_imports::{FoundFile, ImportHost, NewFile, NewTables, NewText, NotBegun, ReadBy, SourceFile};
use sw_scripts::ScriptedSession;
use sw_session_api::{ChangeKind, JobId, OpenedFile};
use sw_session_host::Tasks;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

/// A session, as an import made in it sees it.
pub struct InSession<H: DataHost> {
    process: Arc<H>,
    session: Arc<H::Session>,
    /// The place of the command that began it, taken as long as its work runs; `None` for a window of the app.
    _place: Option<Taken>,
    /// The person let it have the room to keep, once that is known.
    may_fill: AtomicBool,
}

impl<H: DataHost> InSession<H> {
    /// `session` of `process` for work that has its place elsewhere, or needs none.
    pub fn new(process: &Arc<H>, session: Arc<H::Session>) -> Self {
        Self {
            process: Arc::clone(process),
            session,
            _place: None,
            may_fill: AtomicBool::new(false),
        }
    }

    /// The session.
    pub(crate) fn session(&self) -> &Arc<H::Session> {
        &self.session
    }
}

impl<H: DataHost> ImportHost for InSession<H> {
    fn work(&self) -> &sw_jobs::Work {
        self.session.work()
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        self.session.tasks()
    }

    fn store(&self) -> Arc<Store> {
        Arc::clone(self.session.tapes().captures().store())
    }

    fn maker(&self, actor: ActorId) -> Maker {
        // one that left counts as a tool, as its acts do
        let kind = self.process.actors().get(actor).map_or(ActorKind::Tool, |info| info.kind);
        let by = crate::filled::writes_as(&*self.session, actor, kind);
        Maker { by, record: sw_capture::run_record() }
    }

    fn goes_on(&self, actor: ActorId) -> bool {
        self.process.actors().goes_on(actor)
    }

    fn room(&self) -> Option<Bytes<u64>> {
        let keep = locked(self.process.settings()).settings_of(self.session.id()).data.keep_free;
        let keep = if self.may_fill.load(Ordering::Relaxed) {
            Bytes::new(0)
        } else {
            keep
        };
        let free = self.session.free()?;
        Some(Bytes::new(free.get().saturating_sub(keep.get())))
    }

    fn weighs(&self, size: Bytes<u64>) -> Weighs {
        let data = locked(self.process.settings()).settings_of(self.session.id()).data;
        Weighs {
            size,
            free: self.session.free(),
            ask_above: data.ask_above,
            keep_free: data.keep_free,
        }
    }

    fn let_fill(&self) {
        self.may_fill.store(true, Ordering::Relaxed);
    }

    fn take_sound(&self, actor: ActorId, sound: FoundFile) -> Result<OpenedFile, String> {
        self.process.take_sound(&self.session, actor, sound)
    }

    fn listed(&self, path: &str) {
        crate::filled::changed(&*self.session, path);
    }

    fn note(&self, what: ChangeKind) {
        self.session.tell(what);
    }
}

/// The session the caller of `cx` is on, as an import or a table made from a track sees it, and who that is. A place is taken for it.
pub(crate) fn host<H: DataHost>(process: &Arc<H>, cx: &CallContext) -> Result<(Arc<InSession<H>>, ActorId), Error> {
    let session = process.session_of(cx)?;
    let me = process.actors().me(connection(cx)).map_err(|unknown| Error::denied(unknown.to_string()))?;
    let place = process.desk().imports_running.take(caller_of(process.actors(), &me));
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
async fn source(process: &impl DataHost, cx: &CallContext, host: &dyn ImportHost, from: ImportFromOwned) -> Reply<SourceFile> {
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
async fn on_disk(process: &impl DataHost, cx: &CallContext, host: &dyn ImportHost, path: &str) -> Reply<SourceFile> {
    use sw_data_api::DiskError;
    use sw_session_api::SessionError;
    use sw_session_host::host::blocking;

    let named = process.file_to_import(cx, path);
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
pub(crate) fn size(process: &impl DataHost, cx: &CallContext, new: Option<&serde_json::Value>) -> Result<Option<u64>, ()> {
    let from = new.and_then(|new| new.get("from")).ok_or(())?;
    let Some(path) = from.get("Disk").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    // for an agent on another PC the person is asked about the file as this runs, so the command gets it only later (AI-32)
    let file = process
        .meant_from_afar(cx, (leaves::IMPORTING, path))
        .or_else(|| process.file_to_import(cx, path).ok());
    Ok(file.and_then(|file| std::fs::metadata(file).ok()).map(|meta| meta.len()))
}

/// A page reads no file by its path.
#[cfg(target_arch = "wasm32")]
pub(crate) fn size(_process: &impl DataHost, _cx: &CallContext, _new: Option<&serde_json::Value>) -> Result<Option<u64>, ()> {
    Ok(None)
}

#[cfg(target_arch = "wasm32")]
#[expect(clippy::unused_async, reason = "the app on a PC waits for its disk here")]
async fn on_disk(_process: &impl DataHost, _cx: &CallContext, _host: &dyn ImportHost, _path: &str) -> Reply<SourceFile> {
    Err(Error::unavailable("a page reads no file by its path").into())
}

pub(crate) async fn preview(
    process: &Arc<impl DataHost>,
    cx: &CallContext,
    from: ImportFromOwned,
    choices: Option<CsvChoicesOwned>,
) -> Reply<ImportPreviewOwned> {
    let (host, me) = host(process, cx)?;
    let file = source(&**process, cx, &*host, from).await?;
    let host: Arc<dyn ImportHost> = host;
    let importer = process.desk().importer();
    // a caller that hangs up drops this, which ends the work
    let came = sw_imports::preview_text(&host, me, importer, (file, choices)).ended().await;
    came.map_err(|error| match sw_imports::data_error(&error) {
        Ok(error) => CallError::Api(error),
        Err(why) => Error::unavailable(why).into(),
    })
}

pub(crate) async fn import(process: &Arc<impl DataHost>, cx: &CallContext, mut new: NewImportOwned) -> Reply<JobId> {
    let (host, me) = host(process, cx)?;
    let becomes = core::mem::replace(&mut new.becomes, ImportAsOwned::Table(None));
    let how = how(&**process, becomes, &new.from)?;
    let from = core::mem::replace(&mut new.from, ImportFromOwned::Text(MaxLen::default()));
    let is_on_disk = matches!(from, ImportFromOwned::Disk(_));
    let file = source(&**process, cx, &*host, from).await?;
    let size = if is_on_disk { file.size() } else { Bytes::new(0) };
    let leave = leaves::import_leave(&**process, cx, &*host.session, (new.path.0.as_str(), new.replace, size)).await?;
    host.may_fill.store(leave.lets.fills, Ordering::Relaxed);
    let host: Arc<dyn ImportHost> = host;
    let importer = process.desk().importer();
    take_in((&host, me), (how, importer), (file, &new, leave.over)).await
}

/// Begins to take `file` in for `me` as `how` says, to where `new` puts it: in the place of what was `seen` there alone.
/// `importer` reads a text.
async fn take_in(
    (host, me): (&Arc<dyn ImportHost>, ActorId),
    (how, importer): (How, Importer),
    (file, new, seen): (SourceFile, &NewImportOwned, Option<Mark>),
) -> Reply<JobId> {
    let store = host.store();
    let begun = match how {
        How::File => {
            let new = NewFile::of(&store, file, new).map_err(CallError::Api)?;
            sw_imports::import_file(host, me, new.held_to(seen))
        }
        How::Table(choices) => {
            let new = NewText::of(&store, file, choices, new).map_err(CallError::Api)?;
            sw_imports::import_text(host, me, importer, new.held_to(seen))
        }
        How::Tracks(by) => return recording(host, me, by, file).await,
        How::Tables(by) => {
            let new = NewTables::of(&store, file, new).map_err(CallError::Api)?;
            sw_imports::import_tables(host, me, by, new.held_to(seen))
        }
    };
    begun.map_err(|error| not_begun(&error).into())
}

/// How `data.import` takes a file in.
enum How {
    /// As it is.
    File,
    /// As a table of a text, read with these choices or a guess.
    Table(Option<CsvChoicesOwned>),
    /// Onto the timeline, by an importer.
    Tracks(ReadBy),
    /// As the tables an importer finds in it.
    Tables(ReadBy),
}

/// How a file `from` there `becomes` what a call asks for.
fn how(process: &impl DataHost, becomes: ImportAsOwned, from: &ImportFromOwned) -> Reply<How> {
    match becomes {
        ImportAsOwned::Table(choices) => Ok(How::Table(choices)),
        ImportAsOwned::File => Ok(How::File),
        ImportAsOwned::By { importer, settings } => chosen(process, (&importer, settings.as_str()), from),
        ImportAsOwned::Unknown(_) => Err(Error::unimplemented("this version cannot make that of a file").into()),
    }
}

/// The importer that a call names with `settings` for a file `from` there, as it is in use now.
fn chosen(process: &impl DataHost, (named, settings): (&StepRefOwned, &str), from: &ImportFromOwned) -> Reply<How> {
    let refused = |why| CallError::Api(DataError::Importer { why });
    let modules = process.modules_in_use();
    let chosen = sw_step_tries::chosen_importer(&modules, named, settings).map_err(refused)?;
    if chosen.makes == ImporterMakes::File {
        return Ok(How::File);
    }
    if chosen.makes == ImporterMakes::Tracks && !matches!(from, ImportFromOwned::Disk(_)) {
        return Err(refused(ImporterError::NeedsFile));
    }
    let by = ReadBy {
        importer: process.desk().importer(),
        in_use: modules.readers,
        read_as: ReadAs {
            reader: ReaderId { module: chosen.module, reader: chosen.reader },
            settings: chosen.settings,
        },
    };
    Ok(if chosen.makes == ImporterMakes::Tracks {
        How::Tracks(by)
    } else {
        How::Tables(by)
    })
}

/// Has the recording in `file` read onto the timeline for `me`, as `by` says. It waits until the file was looked at, not until
/// it is read.
async fn recording(host: &Arc<dyn ImportHost>, me: ActorId, by: ReadBy, file: SourceFile) -> Reply<JobId> {
    let unread = || CallError::Api(DataError::Importer { why: ImporterError::Unread });
    // a caller that hangs up drops this, which ends the look
    match sw_imports::import_recording(host, me, by, file).ended().await {
        Ok(Ok(opened)) => Ok(opened.job),
        // the sentences of a reader may quote the file, so a caller gets none of them
        Ok(Err(why)) => {
            crate::marks::not_read(&why);
            Err(unread())
        }
        Err(error @ ImportError::Module(_)) => {
            crate::marks::not_read(&error.to_string());
            Err(unread())
        }
        Err(error) => Err(match sw_imports::data_error(&error) {
            Ok(error) => CallError::Api(error),
            Err(why) => Error::unavailable(why).into(),
        }),
    }
}

pub(crate) fn not_begun(error: &NotBegun) -> Error {
    match error {
        NotBegun::Stopped => Error::denied(sw_actors::Refusal::Stopped.to_string()),
        NotBegun::Busy | NotBegun::OtherProject | NotBegun::Thread(_) => Error::unavailable(error.to_string()),
    }
}
