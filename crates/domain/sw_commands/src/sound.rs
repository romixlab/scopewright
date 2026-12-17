//! `session.open_sound`: a sound file (WAV, FLAC) opened into the session as a run of the gathering tape, or of a tape
//! of its own (FILE-2, PLAT-8).
//!
//! The file is read in pure Rust ([sw_sound]) and its samples written on a series track of its run, which then
//! closes; the store holds the sound from then on, so a saved project keeps it without the file. A person's path is
//! used as given. An agent's is relative to the app's sounds folder, and reaches any file the user can read while the
//! setting `agents.read_anywhere` is on, else only the folder (AI-9). A file at least as
//! large as the setting `session.new_tape_offer_bytes` that joined the gathering tape is offered a tape of its own.

use crate::calls::cut;
use crate::calls::tape_error;
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use std::path::{Path, PathBuf};
use sw_api_types::{SessionTime, TAPE_NAME_MAX};
use sw_capture::Tick;
use sw_session::Joins;
use sw_session_api::{OpenedFile, SessionError};
use sw_sound::{SoundError, SoundFile};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What the log says of a sound file that did not open.
const NOT_OPENED: &str = "a sound file did not open";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Opens the sound file at `path` as a run of the caller's session, from `start` or else from now, on the gathering
/// tape or on a tape of its own when `own_tape`. The file is written without the tapes' lock, which the app takes
/// every frame.
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str, (start, own_tape): (Option<SessionTime>, bool)) -> Reply<OpenedFile> {
    open_placed(process, cx, path, (start, own_tape, false))
}

/// [open] where, without a `start`, a file made by `by_header` starts at the time its own header says it was made (a
/// Broadcast WAV's `bext` origination), else now (FILE-3).
pub(crate) fn open_placed(
    process: &Process,
    cx: &CallContext,
    path: &str,
    (start, own_tape, by_header): (Option<SessionTime>, bool, bool),
) -> Reply<OpenedFile> {
    let file = sound_file(process, cx, path)?;
    let session = process.session(cx);
    let mut sound = SoundFile::open_path(&file).map_err(|e| refused(&SoundError::File(e)))?;
    let name = tape_name(&file);
    let large = std::fs::metadata(&file).is_ok_and(|meta| meta.len() >= locked(&process.tape_settings).new_tape_offer_bytes.get());
    let joins = if own_tape {
        Joins::Own(Some(name.clone()))
    } else {
        Joins::Gathering
    };
    let made = || by_header.then(|| header_time(&file, session.clock.wall_zero())).flatten();
    let start = start.or_else(made).unwrap_or_else(|| session.clock.now());
    let mut run = session.tapes().begin_file(&joins).map_err(tape_error)?;
    let opened = match sw_sound::write(run.capture(), &mut sound, &name, Tick(start.raw())) {
        Ok(opened) => opened,
        Err(error) => {
            if let Err(left) = run.abort() {
                marks::sound_failed(NOT_OPENED, &left);
            }
            return Err(refused(&error));
        }
    };
    let end = SessionTime::new(Nanos::new(opened.span.end().0));
    let at = session.change_tapes(|tapes| tapes.add_file(run, joins, (start, end))).map_err(tape_error)?;
    Ok(OpenedFile { at, offer_own_tape: large && !own_tape })
}

/// Where on the session's clock, whose time 0 is `wall_zero` in UTC, the file says it was made.
fn header_time(file: &Path, wall_zero: Tick) -> Option<SessionTime> {
    let made = sw_sound::origination(file)?;
    Some(SessionTime::new(Nanos::new(made.get().checked_sub(wall_zero.0)?)))
}

/// The file `path` names for the caller: a person's as given, an agent's as its reach allows a read.
fn sound_file(process: &Process, cx: &CallContext, path: &str) -> Reply<PathBuf> {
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

/// The answer to a sound that did not open.
fn refused(error: &SoundError) -> CallError<SessionError> {
    marks::sound_failed(NOT_OPENED, error);
    match error {
        SoundError::File(_) | SoundError::TooLong { .. } | SoundError::NotSound(_) => CallError::Api(SessionError::NotSound),
        _ => CallError::Api(SessionError::Io),
    }
}
