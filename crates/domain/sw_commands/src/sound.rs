//! `session.tapes.open_sound`: a sound file opened into the session as a run of the gathering tape, or
//! of a tape of its own (FILE-2, PLAT-8).
//!
//! The app's own reader of sound files looks at the file and then reads it, both in the worker's process ([sw_data::import]):
//! the app itself parses nothing of a file from outside. A job ([crate::reading]) writes the samples on a series track of
//! the file's run, which then closes; the store holds the sound from then on, so a saved project keeps it without the file.
//! A person's path is used as given. An agent's is looked up in the app's sounds folder, then in its projects folder
//! ([folder_of]), and reaches any file the user can read while the setting `agents.read_anywhere` is on, else only
//! these folders (AI-9).
//! A file at least as large as the setting `session.new_tape_offer_bytes` that joins the gathering tape is offered a
//! tape of its own. A session without a disk refuses a file whose samples do not fit its RAM limit, before reading.

use crate::edits::Who;
use crate::marks;
use crate::memory::Room;
use crate::process::Process;
use crate::reading::{self, Plan, Readers, Rewrite};
use crate::state::Session;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_capture::Tick;
use sw_data::import::{FileBytes as _, ImportError, Looked, ModuleFault, ReadAs};
use sw_imports::SourceFile;
use sw_items::tape::FileDate;
use sw_paths::Folders;
use sw_session::Joins;
use sw_session_api::{OpenedFile, SessionError, Spill};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_sound::{FoundSound, MadeSource, SoundError, Stored};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What the log says of a sound file that did not open.
pub(crate) const NOT_OPENED: &str = "a sound file did not open";

/// The path of the job of a sound the person takes in from the import window: what a command that opened it would have.
const WINDOW: &str = "session.tapes.open_file";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A sound file found and opened, not read yet.
pub(crate) struct Found {
    /// The file, open: what was looked at is what is read.
    pub(crate) source: SourceFile,
    /// When it was last modified, as UTC since the Unix epoch; none where that is no date (FILE-13).
    pub(crate) modified: Option<Nanos<i64>>,
    /// How its reader read it, and reads it again.
    pub(crate) read_as: ReadAs,
    /// What its reader found in it.
    pub(crate) looked: Looked,
    /// The sound in that.
    pub(crate) sound: FoundSound,
    /// Bytes its samples take in the store; the file's size where nothing counts them.
    pub(crate) bytes: Bytes,
}

/// Where a sound file's first sample goes, and what dates the run there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Start {
    /// Where, on the session's clock.
    pub(crate) at: SessionTime,
    /// What says the file was made then; `None` for a time asked or now (FILE-13).
    pub(crate) dated: Option<FileDate>,
}

impl Start {
    /// At `at`, undated: a time asked, or now.
    pub(crate) fn undated(at: SessionTime) -> Self {
        Self { at, dated: None }
    }
}

/// Where a sound file's run goes.
pub(crate) enum Placing {
    /// On the gathering tape, a track of its own.
    Gathering,
    /// On a tape of its own, named after the file.
    OwnTape,
    /// Onto the track of an earlier file, a layer of it (FILE-4).
    Layer(Layer),
}

/// The track of an earlier file a sound file is placed onto (FILE-4).
pub(crate) struct Layer {
    /// The tape of its run, which the new run joins.
    pub(crate) tape: TapeId,
    /// The track, which the new run writes on.
    pub(crate) track: TrackId,
    /// The name of the earlier file, which names the track: the new run writes under it to land on that track.
    pub(crate) file: MaxLen<String, TAPE_NAME_MAX>,
    /// How the track stores a sample once the file is on it: the narrowest that holds both the file's samples and
    /// the track's (FILE-10). The new run stores so, so the store shows every run on it.
    pub(crate) stored: Stored,
    /// The runs the track shows, oldest first, written anew as `stored` where the track widens; empty where not.
    pub(crate) rewrites: Vec<Rewrite>,
    /// Bytes those runs take written anew.
    pub(crate) rewritten: Bytes,
}

/// Opens the sound file at `path` as a run of the caller's session, from `start` or else from now, on the gathering
/// tape or on a tape of its own when `own_tape`: a job reads it.
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str, (start, own_tape): (Option<SessionTime>, bool)) -> Reply<OpenedFile> {
    let session = process.session(cx)?;
    let found = find(process, cx, path)?;
    let start = Start::undated(start.unwrap_or_else(|| session.clock.now()));
    let placing = if own_tape { Placing::OwnTape } else { Placing::Gathering };
    let who = session.who(cx)?;
    read(process, (&session, who), found, (start, placing, Spill::Later), "session.tapes.open_sound")
}

/// Finds the sound file `path` names for the caller and has its reader look at it. It waits for the reader's process.
pub(crate) fn find(process: &Process, cx: &CallContext, path: &str) -> Reply<Found> {
    let file = sound_file(process, cx, path)?;
    let mut source = SourceFile::open(&file).map_err(|error| not_read(&ImportError::Source(error)))?;
    let importer = locked(&process.importer).clone();
    // the app's own reader of sound files has no settings
    let read_as = ReadAs { reader: sw_imports::sound_reader(), settings: Vec::new() };
    let looked = importer.look(&process.modules_in_use().readers, &mut source, &read_as);
    let looked = looked.map_err(|error| not_read(&error))?;
    Found::of(source, read_as, looked, sw_sound::modified(&file)).map_err(|error| refused(&error))
}

impl Found {
    /// The sound that a reader `looked` at in `source` as `read_as` says.
    fn of(source: SourceFile, read_as: ReadAs, looked: Looked, modified: Option<Nanos<i64>>) -> Result<Self, SoundError> {
        let sound = FoundSound::of(&looked.found)?;
        let bytes = sound.bytes_as(sound.stored()).unwrap_or_else(|| source.size());
        Ok(Self { source, modified, read_as, looked, sound, bytes })
    }
}

/// Starts the job that reads `source` into `session` for `who`, as a reader `looked` at it as `read_as` says: from now, on a
/// track of its own. It is what the person takes in from the import window (DATA-15). A large one has the session go to disk
/// first.
///
/// # Errors
///
/// Why nothing is read, in a sentence.
pub(crate) fn take_in(
    process: &Process,
    (session, who): (&Arc<Session>, Who),
    (source, read_as, looked): (SourceFile, ReadAs, Looked),
) -> Result<OpenedFile, String> {
    let found = Found::of(source, read_as, looked, None).map_err(|error| error.to_string())?;
    let is_large = found.bytes >= locked(&process.tape_settings).import_spill_bytes;
    let spill = if is_large { Spill::First } else { Spill::Later };
    let start = Start::undated(session.clock.now());
    read(process, (session, who), found, (start, Placing::Gathering, spill), WINDOW).map_err(|error| error.to_string())
}

/// Starts the job of `command` that reads `found` into `session` for `who` from `start`, where `placing` says. The
/// session spills to disk first when `spill` is [Spill::First], or when the file would not fit its RAM limit
/// otherwise; a session without a disk refuses such a file. The file is written without the tapes' lock, which the
/// app takes every frame.
pub(crate) fn read(
    process: &Process,
    (session, who): (&Arc<Session>, Who),
    found: Found,
    (start, placing, spill): (Start, Placing, Spill),
    command: &'static str,
) -> Reply<OpenedFile> {
    let rewritten = match &placing {
        Placing::Layer(layer) => layer.rewritten,
        Placing::Gathering | Placing::OwnTape => Bytes::new(0),
    };
    let needed = Bytes::new(found.bytes.get().saturating_add(rewritten.get()));
    let spill_first = match crate::memory::room_for(session, needed) {
        Room::Full(memory_max) => return Err(CallError::Api(SessionError::NoRoom { bytes: needed, memory_max })),
        Room::Spill => true,
        Room::Fits => spill == Spill::First && crate::memory::can_spill(session),
    };
    let named = Path::new(found.source.name());
    let file = name_of(named);
    let large = found.source.size() >= locked(&process.tape_settings).new_tape_offer_bytes;
    let gathers = matches!(placing, Placing::Gathering);
    let own = found.sound.stored();
    let (name, joins, layer, (stored, rewrites)) = match placing {
        Placing::Gathering => (name_of(named), Joins::Gathering, None, (own, Vec::new())),
        Placing::OwnTape => (name_of(named), Joins::Own(Some(name_of(named))), None, (own, Vec::new())),
        Placing::Layer(Layer { tape, track, file, stored, rewrites, .. }) => (file, Joins::Tape(tape), Some(track), (stored, rewrites)),
    };
    let bytes = found.bytes;
    let plan = Plan {
        found,
        name,
        file,
        layer,
        joins,
        start,
        stored,
        rewrites,
        spill_first,
        command,
    };
    let readers = Readers {
        importer: locked(&process.importer).clone(),
        in_use: process.modules_in_use().readers,
    };
    let (job, run) = reading::start(session, who, (plan, readers))?;
    Ok(OpenedFile { job, run, bytes, offer_own_tape: large && gathers })
}

/// Where `found` starts without a time asked: the time its own header says it was made (a Broadcast WAV's `bext`
/// origination), dated so, else now, undated (FILE-3, FILE-13).
pub(crate) fn made_or_now(process: &Process, cx: &CallContext, found: &Found) -> Result<Start, Error> {
    let session = process.session(cx)?;
    let made = found.sound.made().filter(|(_, source)| *source == MadeSource::Bext);
    Ok(match made.and_then(|(at, _)| on_session(at, session.clock.wall_zero())) {
        Some(at) => Start { at, dated: Some(FileDate::Bext) },
        None => Start::undated(session.clock.now()),
    })
}

/// What dates a run that stands where `source` says its file was made (FILE-13).
pub(crate) fn file_date(source: MadeSource) -> FileDate {
    match source {
        MadeSource::Bext => FileDate::Bext,
        MadeSource::ListInfo => FileDate::ListInfo,
        MadeSource::FlacTag => FileDate::FlacTag,
        MadeSource::Modified => FileDate::Modified,
    }
}

/// The time `utc`, since the Unix epoch, on the session's clock whose time 0 is `wall_zero` in UTC.
pub(crate) fn on_session(utc: Nanos<i64>, wall_zero: Tick) -> Option<SessionTime> {
    Some(SessionTime::new(Nanos::new(utc.get().checked_sub(wall_zero.0)?)))
}

/// The sound file `path` names for the caller, as [named_file] does in the folder [folder_of] finds.
pub(crate) fn sound_file(process: &Process, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    named_file(process, cx, |folders| folder_of(folders, process.actors.reach(), path), path)
}

/// The folder where the relative `path` of a sound is looked up for a caller who is no person: the sounds folder, or the
/// projects folder where only that one holds the file. What is only for the person there counts as not there.
pub(crate) fn folder_of(folders: &Folders, reach: sw_actors::Reach, path: &str) -> PathBuf {
    let found = |folder: &Path| {
        let file = sw_actors::confine(sw_api_types::ActorKind::Agent, (reach, sw_actors::Access::Read), folder, path).ok()?;
        file.is_file().then_some(file)
    };
    let (sounds, projects) = (folders.sounds(), folders.projects());
    if found(&sounds).is_some() {
        return sounds;
    }
    let is_open_to_agents = |file: PathBuf| !crate::project::is_the_persons(folders, &file).unwrap_or(true);
    if found(&projects).is_some_and(is_open_to_agents) {
        projects
    } else {
        sounds
    }
}

/// The file `path` names for the caller: a person's as given, an agent's as its reach allows a read, from its `folder` on.
pub(crate) fn named_file(process: &Process, cx: &CallContext, folder: impl FnOnce(&Folders) -> PathBuf, path: &str) -> Reply<PathBuf> {
    let me = process
        .actors
        .me(sw_session_host::calls::connection(cx))
        .map_err(|e| Error::denied(e.to_string()))?;
    let files = locked(&process.files).clone();
    let folder = files.as_ref().map_or_else(PathBuf::new, |files| folder(files.folders()));
    let reach = process.actors.reach();
    if me.kind != sw_api_types::ActorKind::Person && !reach.read_anywhere {
        std::fs::create_dir_all(&folder).map_err(|e| {
            marks::sound_failed(NOT_OPENED, &e);
            CallError::Api(SessionError::Io)
        })?;
    }
    let file = sw_actors::confine(me.kind, (reach, sw_actors::Access::Read), &folder, path).map_err(|refused| {
        marks::path_refused(&refused);
        CallError::Api(SessionError::PathRefused)
    })?;
    let is_closed = files.is_some_and(|files| sw_export_programs::closed(files.folders(), &file));
    if me.kind != sw_api_types::ActorKind::Person && is_closed {
        return Err(CallError::Api(SessionError::PathRefused));
    }
    let file = crate::far_reads::given(process, cx, path, file).ok_or(CallError::Api(SessionError::PathRefused))?;
    if !file.is_file() {
        return Err(CallError::Api(SessionError::NotFound));
    }
    Ok(file)
}

/// The file's name cut to `N` bytes: the name of its track, of its own tape (`TAPE_NAME_MAX`) and of its run's file
/// (`sw_items::tape::FILE_NAME_MAX`, FILE-4).
fn name_of<const N: usize>(file: &Path) -> MaxLen<String, N> {
    let name = file.file_name().map_or_else(|| "sound".into(), |name| name.to_string_lossy());
    MaxLen::new(cut(&name, N).to_owned()).expect("cut to N bytes")
}

/// The answer to a sound file that its reader did not look at to its end: it is no sound, it is not there to read, or the
/// reader itself is at fault.
fn not_read(error: &ImportError) -> CallError<SessionError> {
    marks::sound_failed(NOT_OPENED, error);
    match error {
        ImportError::Module(module) if matches!(module.fault, ModuleFault::Refuses(_)) => CallError::Api(SessionError::NotSound),
        ImportError::Source(_) | ImportError::Changed(_) => CallError::Api(SessionError::Io),
        fault => Error::unavailable(fault.to_string()).into(),
    }
}

/// The answer to a sound that did not open.
pub(crate) fn refused(error: &SoundError) -> CallError<SessionError> {
    marks::sound_failed(NOT_OPENED, error);
    match error {
        SoundError::File(_) | SoundError::TooLong { .. } | SoundError::NotSound(_) => CallError::Api(SessionError::NotSound),
        _ => CallError::Api(SessionError::Io),
    }
}
