//! `session.open_sound`: a sound file (WAV, FLAC) opened into the session as a run of the gathering tape, or of a tape
//! of its own (FILE-2, PLAT-8).
//!
//! The file is read in pure Rust ([sw_sound]) by a job ([crate::reading]), its samples written on a series track of
//! its run, which then closes; the store holds the sound from then on, so a saved project keeps it without the file.
//! A person's path is used as given. An agent's is relative to the app's sounds folder, and reaches any file the user
//! can read while the setting `agents.read_anywhere` is on, else only the folder (AI-9).
//! A file at least as large as the setting `session.new_tape_offer_bytes` that joins the gathering tape is offered a
//! tape of its own. A session without a disk refuses a file whose samples do not fit its RAM limit, before reading.

use crate::calls::cut;
use crate::lock::locked;
use crate::marks;
use crate::memory::Room;
use crate::process::Process;
use crate::reading::{self, Plan};
use std::path::{Path, PathBuf};
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId, TrackId};
use sw_capture::Tick;
use sw_items::tape::FILE_NAME_MAX;
use sw_session::Joins;
use sw_session_api::{OpenedFile, SessionError, Spill};
use sw_settings::Bytes;
use sw_sound::{SoundError, SoundFile};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What the log says of a sound file that did not open.
pub(crate) const NOT_OPENED: &str = "a sound file did not open";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// A sound file found and opened, not read yet.
pub(crate) struct Found {
    /// Where it is.
    pub(crate) file: PathBuf,
    /// The file, its header read.
    pub(crate) sound: SoundFile,
    /// Bytes its samples take in the store; the file's size where its header does not count them.
    pub(crate) bytes: Bytes,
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
}

/// Opens the sound file at `path` as a run of the caller's session, from `start` or else from now, on the gathering
/// tape or on a tape of its own when `own_tape`: a job reads it.
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str, (start, own_tape): (Option<SessionTime>, bool)) -> Reply<OpenedFile> {
    let found = find(process, cx, path)?;
    let start = start.unwrap_or_else(|| process.session(cx).clock.now());
    let placing = if own_tape { Placing::OwnTape } else { Placing::Gathering };
    read(process, cx, found, (start, placing, Spill::Later), "session.open_sound")
}

/// Finds the sound file `path` names for the caller and reads its header.
pub(crate) fn find(process: &Process, cx: &CallContext, path: &str) -> Reply<Found> {
    let file = sound_file(process, cx, path)?;
    let sound = SoundFile::open_path(&file).map_err(|e| refused(&SoundError::File(e)))?;
    let bytes = sw_sound::stored_bytes(&sound).unwrap_or_else(|| Bytes::new(std::fs::metadata(&file).map_or(0, |meta| meta.len())));
    Ok(Found { file, sound, bytes })
}

/// Starts the job of `command` that reads `found` into the caller's session from `start`, where `placing` says. The
/// session spills to disk first when `spill` is [Spill::First], or when the file would not fit its RAM limit
/// otherwise; a session without a disk refuses such a file. The file is written without the tapes' lock, which the
/// app takes every frame.
pub(crate) fn read(
    process: &Process,
    cx: &CallContext,
    found: Found,
    (start, placing, spill): (SessionTime, Placing, Spill),
    command: &'static str,
) -> Reply<OpenedFile> {
    let session = process.session(cx);
    let spill_first = match crate::memory::room_for(&session, found.bytes) {
        Room::Full(memory_max) => return Err(CallError::Api(SessionError::NoRoom { bytes: found.bytes, memory_max })),
        Room::Spill => true,
        Room::Fits => spill == Spill::First && crate::memory::can_spill(&session),
    };
    let file = file_name(&found.file);
    let large = std::fs::metadata(&found.file).is_ok_and(|meta| meta.len() >= locked(&process.tape_settings).new_tape_offer_bytes.get());
    let gathers = matches!(placing, Placing::Gathering);
    let (name, joins, layer) = match placing {
        Placing::Gathering => (tape_name(&found.file), Joins::Gathering, None),
        Placing::OwnTape => (tape_name(&found.file), Joins::Own(Some(tape_name(&found.file))), None),
        Placing::Layer(Layer { tape, track, file }) => (file, Joins::Tape(tape), Some(track)),
    };
    let bytes = found.bytes;
    let plan = Plan { found, name, file, layer, joins, start, spill_first, command };
    let (job, run) = reading::start(&session, cx, plan)?;
    Ok(OpenedFile { job, run, bytes, offer_own_tape: large && gathers })
}

/// Where a sound file starts without a time asked: the time its own header says it was made (a Broadcast WAV's
/// `bext` origination), else now (FILE-3).
pub(crate) fn made_or_now(process: &Process, cx: &CallContext, file: &Path) -> SessionTime {
    let session = process.session(cx);
    header_time(file, session.clock.wall_zero()).unwrap_or_else(|| session.clock.now())
}

/// Where on the session's clock, whose time 0 is `wall_zero` in UTC, the file says it was made.
fn header_time(file: &Path, wall_zero: Tick) -> Option<SessionTime> {
    on_session(sw_sound::origination(file)?, wall_zero)
}

/// The time `utc`, since the Unix epoch, on the session's clock whose time 0 is `wall_zero` in UTC.
pub(crate) fn on_session(utc: Nanos<i64>, wall_zero: Tick) -> Option<SessionTime> {
    Some(SessionTime::new(Nanos::new(utc.get().checked_sub(wall_zero.0)?)))
}

/// The file `path` names for the caller: a person's as given, an agent's as its reach allows a read.
pub(crate) fn sound_file(process: &Process, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    let me = process.actors.me(crate::calls::connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let files = locked(&process.files).clone();
    let folder = files.map_or_else(PathBuf::new, |files| files.folders().sounds());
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
    if !file.is_file() {
        return Err(CallError::Api(SessionError::NotFound));
    }
    Ok(file)
}

/// The name of the file's track, and of its tape when it has one of its own: the file's, cut to the length a tape
/// name takes.
fn tape_name(file: &Path) -> MaxLen<String, TAPE_NAME_MAX> {
    let name = file.file_name().map_or_else(|| "sound".into(), |name| name.to_string_lossy());
    MaxLen::new(cut(&name, TAPE_NAME_MAX).to_owned()).expect("cut to TAPE_NAME_MAX")
}

/// The name a run of a file keeps: the file's, cut to the length a run's file name takes (FILE-4).
fn file_name(file: &Path) -> MaxLen<String, FILE_NAME_MAX> {
    let name = file.file_name().map_or_else(|| "sound".into(), |name| name.to_string_lossy());
    MaxLen::new(cut(&name, FILE_NAME_MAX).to_owned()).expect("cut to FILE_NAME_MAX")
}

/// The answer to a sound that did not open.
pub(crate) fn refused(error: &SoundError) -> CallError<SessionError> {
    marks::sound_failed(NOT_OPENED, error);
    match error {
        SoundError::File(_) | SoundError::TooLong { .. } | SoundError::NotSound(_) => CallError::Api(SessionError::NotSound),
        _ => CallError::Api(SessionError::Io),
    }
}
