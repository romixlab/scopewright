//! A file of items opened by its path, such as a capture of network packets (NET-2).
//!
//! It goes the way of a sound file ([crate::reading]): the app's own reader of the kind looks at the file and then reads it,
//! both in the worker's process, and a job writes the items on a run that nothing shows until one entry of the caller puts
//! it on the gathering tape. The run starts where the file says its first item was, else now. Once the items are there, the
//! decoder of the kind is attached to them.
//!
//! Another kind of file is another variant of [ItemsFile] and a reader of it in `sw_readers`.

use crate::edits::Who;
use crate::marks;
use crate::memory::{self, Room};
use crate::process::Process;
use crate::reading::{self, Halt, READING, Readers, SPILLING, TASK};
use crate::session::host_of;
use crate::sound::{NOT_OPENED, Start, folder_of, name_of, named_file, not_read, on_session};
use crate::state::Session;
use crate::working::PROJECT_CLOSED;
use core::cell::Cell;
use core::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{LimitError, SessionTime};
use sw_attach::{At, Decoders, Texts};
use sw_data::import::{FileBytes as _, Looked, ReadAs, Recorded, RestOwned};
use sw_data::import::{ReaderId, RecordingOwned, StartOwned};
use sw_imports::SourceFile;
use sw_items::net::FRAMES_LABEL;
use sw_items::tape::{FILE_DIMENSION, FILE_NAME_MAX, FileDate};
use sw_jobs::{Ended, Stop};
use sw_session::{FileImport, Import, ImportRun, ItemsImport, Joins, is_no_items};
use sw_session_api::{ChangeKind, FileOpened, JOBS_MAX, JobId, OpenedFile, SessionError, Spill};
use sw_session_host::calls::tape_error;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The command's path, the job's.
const COMMAND: &str = "session.tapes.open_file";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A kind of file that holds items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemsFile {
    /// A capture of network packets, pcap or pcapng.
    Packets,
}

impl ItemsFile {
    /// The kind of file with the `extension`, in lower case.
    pub(crate) fn of(extension: &str) -> Option<Self> {
        sw_imports::PACKETS_EXTENSIONS.contains(&extension).then_some(Self::Packets)
    }

    /// The app's own reader of it.
    fn reader(self) -> ReaderId {
        match self {
            Self::Packets => sw_imports::packets_reader(),
        }
    }

    /// What dates its run where the file says its time.
    fn date(self) -> FileDate {
        match self {
            Self::Packets => FileDate::Packets,
        }
    }

    /// The decoder of its items, and the label of the track it reads.
    fn decoder(self) -> (&'static str, &'static str) {
        match self {
            Self::Packets => ("net", FRAMES_LABEL),
        }
    }
}

/// A file to read into the session, and where it goes.
struct Plan {
    kind: ItemsFile,
    source: SourceFile,
    read_as: ReadAs,
    looked: Looked,
    /// The recording in it.
    found: RecordingOwned,
    file: MaxLen<String, FILE_NAME_MAX>,
    start: Start,
    readers: Readers,
    /// Whether the session spills to disk before the items go in.
    spill_first: bool,
}

/// What attaches a decoder once the items are there.
struct Attaching {
    decoders: Arc<Decoders>,
    texts: Arc<dyn Texts>,
}

/// Opens the file at `path`, a `kind` of items, on the gathering tape from `at`, or else where it says, or asks first whether
/// the session spills. It waits for the reader's process.
pub(crate) fn open(
    process: &Process,
    cx: &CallContext,
    (path, kind): (&str, ItemsFile),
    (at, spill): (Option<SessionTime>, Spill),
) -> Reply<FileOpened> {
    let session = process.session(cx)?;
    let file = named_file(process, cx, |folders| folder_of(folders, process.actors.reach(), path), path)?;
    let mut source = SourceFile::open(&file).map_err(|error| not_read(&sw_data::import::ImportError::Source(error)))?;
    let bytes = source.size();
    if spill == Spill::Ask && bytes >= locked(&process.tape_settings).import_spill_bytes && memory::can_spill(&session) {
        return Ok(FileOpened::SpillAsked { bytes });
    }
    let spill_first = match memory::room_for(&session, bytes) {
        Room::Full(memory_max) => return Err(CallError::Api(SessionError::NoRoom { bytes, memory_max })),
        Room::Spill => true,
        Room::Fits => spill == Spill::First && memory::can_spill(&session),
    };
    let readers = Readers {
        importer: locked(&process.importer).clone(),
        in_use: process.modules_in_use().readers,
    };
    let read_as = ReadAs { reader: kind.reader(), settings: Vec::new() };
    let looked = readers.importer.look(&readers.in_use, &mut source, &read_as);
    let looked = looked.map_err(|error| unreadable(not_read(&error)))?;
    let found = recording(&looked)?;
    let start = at.map_or_else(|| started(&session, (&found, kind)), Start::undated);
    let name = name_of(Path::new(source.name()));
    let plan = Plan {
        kind,
        source,
        read_as,
        looked,
        found,
        file: name,
        start,
        readers,
        spill_first,
    };
    let attaching = Attaching {
        decoders: Arc::clone(&process.decoders),
        texts: process.scripts.clone(),
    };
    begin(&session, session.who(cx)?, (plan, bytes), attaching).map(FileOpened::Items)
}

/// `error` of a reader that refused the file, which is no sound that the caller asked for.
fn unreadable(error: CallError<SessionError>) -> CallError<SessionError> {
    match error {
        CallError::Api(SessionError::NotSound) => CallError::Api(SessionError::NotOpenable),
        other => other,
    }
}

/// The one recording of items in what was `looked` at.
fn recording(looked: &Looked) -> Reply<RecordingOwned> {
    match looked.found.recordings.as_slice() {
        [recording] if is_no_items(recording).is_none() => Ok(recording.clone()),
        _ => Err(CallError::Api(SessionError::NotOpenable)),
    }
}

/// Where the run of what was `found` starts: where the file says, dated so, else now.
fn started(session: &Session, (found, kind): (&RecordingOwned, ItemsFile)) -> Start {
    let said = match &found.start {
        Some(StartOwned::Utc { at, .. }) => on_session(ww_si::Nanos::new(at.0), session.clock.wall_zero()),
        _ => None,
    };
    match said {
        Some(at) => Start { at, dated: Some(kind.date()) },
        None => Start::undated(session.clock.now()),
    }
}

/// Begins the import of the file of `plan`, of so many bytes, and the job of `who` that reads it.
fn begin(session: &Arc<Session>, who: Who, (plan, bytes): (Plan, Bytes<u64>), attaching: Attaching) -> Reply<OpenedFile> {
    let about = plan.found.about.clone();
    let (import, run) = session.tapes().begin_import(&Joins::Gathering, about, plan.start.at).map_err(tape_error)?;
    let id = run.run;
    let phase = if plan.spill_first { SPILLING } else { READING };
    let Ok((job, stop)) = session.work.jobs().start(COMMAND, who.id, phase) else {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: JOBS_MAX as u32 } }));
    };
    let task = Arc::clone(session);
    let work = Box::pin(async move {
        if plan.spill_first && !reading::spilled(&task, (job, &stop)).await {
            return;
        }
        let (reads, tasks) = (Arc::clone(&task), Arc::clone(&task.tasks));
        let work = async move || read(&reads, plan, (&who, import, run), (job, &stop), &attaching).await;
        if let Err(error) = reading::aside(&*tasks, work).await {
            marks::sound_failed(NOT_OPENED, &error);
            reading::end(&task, job, Ended::Failed(&error.to_string()));
        }
    });
    if let Err(error) = session.tasks.spawn(TASK, work) {
        // the work was dropped with its import, which took itself back
        marks::sound_failed(NOT_OPENED, &error);
        session.work.jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
    Ok(OpenedFile { job, run: id, bytes, offer_own_tape: false })
}

/// Runs the job of `who`: has the items written, shows them and attaches their decoder.
async fn read(
    session: &Arc<Session>,
    plan: Plan,
    (who, import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
    attaching: &Attaching,
) {
    let (kind, track) = (plan.kind, file_of(&plan.found));
    match taken(session, plan, (who, import, run), (job, stop)) {
        Ok(mut missing) => {
            if let Err(why) = decoded(session, who, (kind, &track), attaching).await {
                let why = format!("its items are not decoded: {why}");
                missing = Some(missing.map_or(why.clone(), |missing| format!("{missing}; {why}")));
            }
            reading::tell_missing(session, job, missing.as_deref());
            reading::end(session, job, Ended::Done);
        }
        Err(halt) => halt.end(session, job),
    }
}

/// The file that the tracks of what was `found` name.
fn file_of(found: &RecordingOwned) -> String {
    let mut named = found.tracks.iter().flat_map(|track| &track.def.dimensions);
    named
        .find(|dimension| dimension.name == FILE_DIMENSION)
        .map_or_else(String::new, |file| file.value.clone())
}

/// Takes the file of `plan` in and shows it as one entry of `who`; gives what of it is missing. Whatever ends it before that
/// takes back what was written.
fn taken(
    session: &Arc<Session>,
    plan: Plan,
    (who, import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
) -> Result<Option<String>, Halt> {
    let Plan { mut source, read_as, looked, found, file, start, readers, .. } = plan;
    let may_write = sw_sound::may_write(reading::room_of(session));
    let mut items = ItemsImport::new((Arc::clone(import.captures().store()), import.name()), (found, run), may_write);
    let told = Cell::new(None);
    let go = |at: sw_data::import::Progress| {
        if stop.asked() {
            return ControlFlow::Break(());
        }
        let done = reading::permille(at.read, Some(at.of));
        if told.replace(Some(done)) != Some(done) {
            reading::progress(session, job, done, READING);
        }
        ControlFlow::Continue(())
    };
    let recorded = Recorded { read_as: &read_as, looked: &looked };
    let read = readers.importer.read_recordings(&readers.in_use, &mut source, recorded, &mut items, &go);
    let rest = read.map_err(Halt::Read)?;
    let arrived = items.arrived().ok_or(Halt::Empty("The file holds no items."))?;
    // its hold on the store goes first: a run that is still written to cannot be taken back
    drop(items);
    let brought = Import { copies: &[], file: Some(file), dated: start.dated };
    let shown = session.edit_as(who, |tapes, by| tapes.finish_import(by, import, (arrived, Joins::Gathering, brought)));
    session.note(ChangeKind::Entry(shown.map_err(Halt::Item)?.entry));
    Ok(missing(&looked, &rest))
}

/// What of the file is missing, as the look and the `rest` of the reading say.
fn missing(looked: &Looked, rest: &RestOwned) -> Option<String> {
    let said = [&looked.found.left_out, &rest.left_out].into_iter().flatten().map(|left| left.text.as_str());
    let noted = [&looked.found.notes, &rest.notes].into_iter().flatten().map(|note| note.text.as_str());
    sw_sound_files::in_few_words(&said.chain(noted).collect::<Vec<_>>())
}

/// Has the decoder of `kind` read the items of `file`, for `who`; else why not.
async fn decoded(session: &Arc<Session>, who: &Who, (kind, file): (ItemsFile, &str), attaching: &Attaching) -> Result<(), String> {
    let key = session.key();
    let at = At {
        session: &host_of(session),
        id: session.id,
        texts: &attaching.texts,
        closed: &|| (session.key() != key).then_some(PROJECT_CLOSED),
    };
    let (decoder, label) = kind.decoder();
    let attached = sw_attach::attach_to_file(&attaching.decoders, at, (who.id, decoder), (label, file)).await;
    attached.map(|_| ()).map_err(|why| why.to_string())
}
