//! A file of items opened by its path, such as a capture of network packets (NET-2).
//!
//! It goes the way of a sound file ([crate::reading]): the app's own reader of the kind looks at the file and then reads it,
//! both in the worker's process, and a job writes the items on a run that nothing shows until one entry of the caller puts
//! it on the gathering tape. The run starts where the file says its first item was, else now. Once the items are there, the
//! decoder of the kind is attached to them.
//!
//! Another kind of file is another variant of [ItemsFile] and a reader of it in `sw_readers`.

use crate::older_lanes::{OLDER_LANES, has_older};
use crate::reading::{self, Halt, READING, Readers, SPILLING, TASK};
use crate::sound::{NOT_OPENED, Start, folder_of, name_of, named_file, not_read, on_session};
use crate::{Room, SoundHost, SoundSession, Undecoded, marks};
use core::cell::Cell;
use core::ops::ControlFlow;
use std::path::Path;
use std::sync::Arc;
use sw_api_types::{LimitError, SessionTime};
use sw_calls::Who;
use sw_data::import::{FileBytes as _, Looked, ReadAs, Recorded, RestOwned};
use sw_data::import::{ReaderId, RecordingOwned, StartOwned};
use sw_imports::SourceFile;
use sw_items::tape::{FILE_DIMENSION, FILE_NAME_MAX, FileDate};
use sw_items::wave::WAVE_SCOPES_PATH;
use sw_jobs::{Ended, Stop};
use sw_net_items::FRAMES_LABEL;
use sw_session::{FileImport, Import, ImportRun, ItemsImport, Joins, is_no_items};
use sw_session_api::{ChangeKind, FileOpened, JOBS_MAX, JobId, OpenedFile, SessionError, Spill};
use sw_session_host::calls::tape_error;
use sw_session_host::lock::locked;
use sw_sound_files::{FewWords, in_words_of};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The command's path, the job's.
const COMMAND: &str = "session.tapes.open_file";

/// Bytes of a file that tell a CAN log from a capture of packets.
const HEAD: Bytes<u32> = Bytes::new(64 << 10);

/// What is said of a file of which its reader left anything out.
const LEFT_OUT: &str = "some of it is left out";

/// The words for what is said of a file of items, the gravest first. The sentences are those of `sw_pcap`, `sw_mcap`,
/// `sw_waves` and `sw_captures`.
const WORDS: [FewWords; 10] = [
    (&[LEFT_OUT], LEFT_OUT),
    (&["packets are longer than"], "long packets are cut"),
    (&["The comments of", "The names or comments of"], "long texts are cut"),
    (&["lie far behind later ones"], "some packets stand late"),
    (&["whose checksum is wrong", "The checksum of"], "some of it may be damaged"),
    (&["are not drawn"], "values that are no number are missing"),
    (&["does not say in what unit"], "its times are taken for nanoseconds"),
    (&["does not say its rate"], "its rate is a guess"),
    (&["Times that go back", "Changes whose time is none"], "some changes stand late"),
    (&["than their signal"], "long values are cut"),
];

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A kind of file that holds items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemsFile {
    /// A capture of network packets, pcap or pcapng.
    Packets,
    /// A CAN log: candump, ASC, or a capture of CAN frames (CAN-8).
    CanLog,
    /// An MCAP file (FILE-28).
    Mcap,
    /// The waveforms of a VCD file (FILE-38).
    Vcd,
    /// The waveforms of an FST file (FILE-40).
    Fst,
    /// The waveforms of a GHW file (FILE-40).
    Ghw,
    /// A capture of sigrok or `PulseView` (FILE-39).
    Sigrok,
    /// What Saleae Logic 2 exports as raw data (FILE-39). Its endings are those of tables and raw bytes too, so it has none of
    /// its own here, and comes by the importer that the person or an agent names.
    Saleae,
}

impl ItemsFile {
    /// The kind of file with the `extension`, in lower case.
    pub(crate) fn of(extension: &str) -> Option<Self> {
        if sw_imports::CAN_LOG_EXTENSIONS.contains(&extension) {
            return Some(Self::CanLog);
        }
        if sw_imports::MCAP_EXTENSIONS.contains(&extension) {
            return Some(Self::Mcap);
        }
        if sw_imports::VCD_EXTENSIONS.contains(&extension) {
            return Some(Self::Vcd);
        }
        if sw_imports::FST_EXTENSIONS.contains(&extension) {
            return Some(Self::Fst);
        }
        if sw_imports::GHW_EXTENSIONS.contains(&extension) {
            return Some(Self::Ghw);
        }
        if sw_imports::SIGROK_EXTENSIONS.contains(&extension) {
            return Some(Self::Sigrok);
        }
        sw_imports::PACKETS_EXTENSIONS.contains(&extension).then_some(Self::Packets)
    }

    /// The kind of `source`, whose extension says it is `self`: a capture may hold CAN frames instead of packets.
    fn by_head(self, source: &SourceFile) -> Reply<Self> {
        if matches!(self, Self::Mcap | Self::Vcd | Self::Fst | Self::Ghw | Self::Sigrok | Self::Saleae) {
            return Ok(self);
        }
        let head = source.head(HEAD).map_err(|error| not_read(&sw_data::import::ImportError::Source(error)))?;
        Ok(if sw_imports::is_can_log(&head) { Self::CanLog } else { self })
    }

    /// The kind of file that `reader` reads; `None` for one that reads no items.
    fn read_by(reader: &ReaderId) -> Option<Self> {
        let kinds = [
            Self::Packets,
            Self::CanLog,
            Self::Mcap,
            Self::Vcd,
            Self::Fst,
            Self::Ghw,
            Self::Sigrok,
            Self::Saleae,
        ];
        kinds.into_iter().find(|kind| kind.reader() == *reader)
    }

    /// The app's own reader of it.
    fn reader(self) -> ReaderId {
        match self {
            Self::Packets => sw_imports::packets_reader(),
            Self::CanLog => sw_imports::can_log_reader(),
            Self::Mcap => sw_imports::mcap_reader(),
            Self::Vcd => sw_imports::vcd_reader(),
            Self::Fst => sw_imports::fst_reader(),
            Self::Ghw => sw_imports::ghw_reader(),
            Self::Sigrok => sw_imports::sigrok_reader(),
            Self::Saleae => sw_imports::saleae_reader(),
        }
    }

    /// What dates its run where the file says its time; none for a simulation, whose time is that of no day, and for
    /// a capture of a logic analyzer, which counts from its start.
    fn date(self) -> Option<FileDate> {
        match self {
            Self::Packets => Some(FileDate::Packets),
            Self::CanLog => Some(FileDate::CanLog),
            Self::Mcap => Some(FileDate::Mcap),
            Self::Vcd | Self::Fst | Self::Ghw | Self::Sigrok | Self::Saleae => None,
        }
    }

    /// The decoder of its items, and the label of the track it reads; none for frames that only a DBC file tells more of, and for
    /// values that are decoded already.
    fn decoder(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Packets => Some(("net", FRAMES_LABEL)),
            Self::CanLog | Self::Mcap | Self::Vcd | Self::Fst | Self::Ghw | Self::Sigrok | Self::Saleae => None,
        }
    }
}

/// A file to read into the session, and where it goes.
struct Plan {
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

/// Has the items decoded once they are there; else why not.
type Decoding = BoxFuture<'static, Result<(), String>>;

/// Opens the file at `path`, a `kind` of items, on the gathering tape from `at`, or else where it says, or asks first whether
/// the session spills. It waits for the reader's process.
pub(crate) fn open<H: SoundHost>(
    process: &H,
    cx: &CallContext,
    (path, kind): (&str, ItemsFile),
    (at, spill): (Option<SessionTime>, Spill),
) -> Reply<FileOpened> {
    let session = process.session(cx)?;
    let (mut source, kind) = source_of(process, cx, (path, kind))?;
    let bytes = source.size();
    if spill == Spill::Ask && bytes >= locked(process.tape_settings()).import_spill_bytes && session.can_spill() {
        return Ok(FileOpened::SpillAsked { bytes });
    }
    let spill_first = spills_first(&*session, bytes, spill)?;
    let readers = process.readers();
    let read_as = ReadAs::by_default(kind.reader(), &readers.in_use);
    let (looked, found) = looked_at(&readers, &mut source, &read_as)?;
    let start = at.map_or_else(|| started(&*session, (&found, kind)), Start::undated);
    let name = name_of(Path::new(source.name()));
    let plan = Plan {
        source,
        read_as,
        looked,
        found,
        file: name,
        start,
        readers,
        spill_first,
    };
    let who = session.who(cx)?;
    let decoding = decoding_of(process, (&session, &who), (&plan.found, kind));
    begin(&session, who, (plan, bytes), decoding).map(FileOpened::Items)
}

/// Reads the file of items that a reader `looked` at in `source` as `read_as` says into `session` for `who`, as `open` does: with
/// the importer that a call named by its id (FILE-26). `None` where that reader reads no items. A large one has the session go
/// to disk first.
///
/// # Errors
///
/// Why nothing is read, in a sentence.
pub fn take_in<H: SoundHost>(
    process: &H,
    (session, who): (&Arc<H::Session>, Who),
    (source, read_as, looked): (SourceFile, ReadAs, Looked),
) -> Option<Result<OpenedFile, String>> {
    let kind = ItemsFile::read_by(&read_as.reader)?;
    let bytes = source.size();
    let is_large = bytes >= locked(process.tape_settings()).import_spill_bytes;
    let begun = || {
        let found = recording(&looked)?;
        let spill_first = spills_first(&**session, bytes, if is_large { Spill::First } else { Spill::Later })?;
        let start = started(&**session, (&found, kind));
        let decoding = decoding_of(process, (session, &who), (&found, kind));
        let plan = Plan {
            file: name_of(Path::new(source.name())),
            source,
            read_as,
            looked,
            found,
            start,
            readers: process.readers(),
            spill_first,
        };
        begin(session, who, (plan, bytes), decoding)
    };
    Some(begun().map_err(|error: CallError<SessionError>| error.to_string()))
}

/// The file at `path` that the caller of `cx` names, and its kind, which its extension says is `kind`.
fn source_of<H: SoundHost>(process: &H, cx: &CallContext, (path, kind): (&str, ItemsFile)) -> Reply<(SourceFile, ItemsFile)> {
    let file = named_file(process, cx, |folders| folder_of(folders, process.actors().reach(), path), path)?;
    let source = SourceFile::open(&file).map_err(|error| not_read(&sw_data::import::ImportError::Source(error)))?;
    let kind = kind.by_head(&source)?;
    Ok((source, kind))
}

/// What has the items of what was `found` decoded for `who`, as their `kind` says; nothing for a kind without a decoder.
fn decoding_of<H: SoundHost>(
    process: &H,
    (session, who): (&Arc<H::Session>, &Who),
    (found, kind): (&RecordingOwned, ItemsFile),
) -> Decoding {
    match kind.decoder() {
        Some((decoder, label)) => process.decoded(session, who, Undecoded { decoder, label, file: file_of(found) }),
        None => Box::pin(async { Ok(()) }),
    }
}

/// Whether `session` spills to disk before `bytes` go in.
fn spills_first(session: &impl SoundSession, bytes: Bytes<u64>, spill: Spill) -> Reply<bool> {
    match session.room_for(bytes) {
        Room::Full(memory_max) => Err(CallError::Api(SessionError::NoRoom { bytes, memory_max })),
        Room::Spill => Ok(true),
        Room::Fits => Ok(spill == Spill::First && session.can_spill()),
    }
}

/// `error` of a reader that refused the file, which is no sound that the caller asked for.
fn unreadable(error: CallError<SessionError>) -> CallError<SessionError> {
    match error {
        CallError::Api(SessionError::NotSound) => CallError::Api(SessionError::NotOpenable),
        other => other,
    }
}

/// What the reader finds in `source`, and the one recording of items in it.
fn looked_at(readers: &Readers, source: &mut SourceFile, read_as: &ReadAs) -> Reply<(Looked, RecordingOwned)> {
    let looked = readers.importer.look(&readers.in_use, source, read_as);
    let looked = looked.map_err(|error| unreadable(not_read(&error)))?;
    let found = recording(&looked)?;
    Ok((looked, found))
}

/// The one recording of items in what was `looked` at.
fn recording(looked: &Looked) -> Reply<RecordingOwned> {
    match looked.found.recordings.as_slice() {
        [recording] if is_no_items(recording).is_none() => Ok(recording.clone()),
        _ => Err(CallError::Api(SessionError::NotOpenable)),
    }
}

/// Where the run of what was `found` starts: where the file says, dated so, else now. A date without a zone is no moment, so
/// a file with such a one starts now.
fn started<S: SoundSession>(session: &S, (found, kind): (&RecordingOwned, ItemsFile)) -> Start {
    let said = match &found.start {
        Some(StartOwned::Utc { at, .. }) => on_session(ww_si::Nanos::new(at.0), session.clock().wall_zero()),
        _ => None,
    };
    match said {
        Some(at) => Start { at, dated: kind.date() },
        None => Start::undated(session.clock().now()),
    }
}

/// Begins the import of the file of `plan`, of so many bytes, and the job of `who` that reads it.
fn begin<S: SoundSession>(session: &Arc<S>, who: Who, (plan, bytes): (Plan, Bytes<u64>), decoding: Decoding) -> Reply<OpenedFile> {
    // the scopes of a simulation are there to pick from, and nothing that a run keeps
    let about = plan.found.about.clone().filter(|about| about.ty.path != WAVE_SCOPES_PATH);
    let (import, run) = session.tapes().begin_import(&Joins::Gathering, about, plan.start.at).map_err(tape_error)?;
    let id = run.run;
    let phase = if plan.spill_first { SPILLING } else { READING };
    let Ok((job, stop)) = session.work().jobs().start(COMMAND, who.id, phase) else {
        return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max: JOBS_MAX as u32 } }));
    };
    let task = Arc::clone(session);
    let work = Box::pin(async move {
        if plan.spill_first && !reading::spilled(&task, (job, &stop)).await {
            return;
        }
        let (reads, tasks) = (Arc::clone(&task), Arc::clone(task.tasks()));
        let work = async move || read(&reads, plan, (&who, import, run), (job, &stop), decoding).await;
        if let Err(error) = reading::aside(&*tasks, work).await {
            marks::sound_failed(NOT_OPENED, &error);
            reading::end(&*task, job, Ended::Failed(&error.to_string()));
        }
    });
    if let Err(error) = session.tasks().spawn(TASK, work) {
        // the work was dropped with its import, which took itself back
        marks::sound_failed(NOT_OPENED, &error);
        session.work().jobs().end(job, Ended::Failed("no task started"));
    }
    session.note(ChangeKind::Jobs);
    Ok(OpenedFile { job, run: id, bytes, offer_own_tape: false })
}

/// Runs the job of `who`: has the items written, shows them and attaches their decoder.
async fn read<S: SoundSession>(
    session: &Arc<S>,
    plan: Plan,
    (who, import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
    decoding: Decoding,
) {
    match taken(session, plan, (who, import, run), (job, stop)) {
        Ok(mut missing) => {
            if let Err(why) = decoding.await {
                let why = format!("its items are not decoded: {why}");
                missing = Some(missing.map_or(why.clone(), |missing| format!("{missing}; {why}")));
            }
            reading::tell_missing(&**session, job, missing.as_deref());
            reading::end(&**session, job, Ended::Done);
        }
        Err(halt) => halt.end(&**session, job),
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
fn taken<S: SoundSession>(
    session: &Arc<S>,
    plan: Plan,
    (who, import, run): (&Who, FileImport, ImportRun),
    (job, stop): (JobId, &Stop),
) -> Result<Option<String>, Halt> {
    let Plan { mut source, read_as, looked, found, file, start, readers, .. } = plan;
    let has_older = has_older(import.captures().store(), &found, &file_of(&found));
    let may_write = sw_sound::may_write(reading::room_of(session));
    let mut items = ItemsImport::new((Arc::clone(import.captures().store()), import.name()), (found, run), may_write);
    let told = Cell::new(None);
    let go = |at: sw_data::import::Progress| {
        if stop.asked() {
            return ControlFlow::Break(());
        }
        let done = reading::permille(at.read, Some(at.of));
        if told.replace(Some(done)) != Some(done) {
            reading::progress(&**session, job, done, READING);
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
    let older = has_older.then(|| OLDER_LANES.to_owned());
    Ok(older.into_iter().chain(missing(&looked, &rest)).reduce(|all, more| format!("{all}; {more}")))
}

/// What of the file is missing, as the look and the `rest` of the reading say.
fn missing(looked: &Looked, rest: &RestOwned) -> Option<String> {
    let left_out = [&looked.found.left_out, &rest.left_out].into_iter().flatten().map(|_| LEFT_OUT);
    let noted = [&looked.found.notes, &rest.notes].into_iter().flatten().map(|note| note.text.as_str());
    in_words_of(&WORDS, &left_out.chain(noted).collect::<Vec<_>>())
}
