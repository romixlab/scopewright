//! `session.open_sound`: a sound file (WAV, FLAC) opened into the session as a tape of its own (FILE-2).
//!
//! The file is read in pure Rust ([sw_sound]) and its samples written on a series track of the tape's run, which then
//! closes; the store holds the sound from then on, so a saved project keeps it without the file. An agent's path is
//! joined to the app's sounds folder and kept inside it (AI-9); a person's path is used as given.

use crate::calls::cut;
use crate::calls::tape_error;
use crate::lock::locked;
use crate::marks;
use crate::process::Process;
use std::path::{Path, PathBuf};
use sw_api_types::{SessionTime, TAPE_NAME_MAX, TapeId};
use sw_capture::Tick;
use sw_session_api::SessionError;
use sw_sound::{SoundError, SoundFile};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// What the log says of a sound file that did not open.
const NOT_OPENED: &str = "a sound file did not open";

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Opens the sound file at `path` as a tape of the caller's session, from `start` or else from now. The file is
/// written without the tapes' lock, which the app takes every frame.
pub(crate) fn open(process: &Process, cx: &CallContext, path: &str, start: Option<SessionTime>) -> Reply<TapeId> {
    let file = sound_file(process, cx, path)?;
    let session = process.session(cx);
    let mut sound = SoundFile::open_path(&file).map_err(|e| refused(&SoundError::File(e)))?;
    let name = tape_name(&file);
    let start = start.unwrap_or_else(|| session.clock.now());
    let mut run = session.tapes().begin_file().map_err(tape_error)?;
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
    session.change_tapes(|tapes| tapes.add_file(run, name, (start, end))).map_err(tape_error)
}

/// The file `path` names for the caller: a person's as given, an agent's inside the sounds folder.
fn sound_file(process: &Process, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    let me = process.actors.me(crate::calls::connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let files = locked(&process.files).clone();
    let folder = files.map_or_else(PathBuf::new, |files| files.folders().sounds());
    if me.kind != sw_api_types::ActorKind::Person {
        std::fs::create_dir_all(&folder).map_err(|e| {
            marks::sound_failed(NOT_OPENED, &e);
            CallError::Api(SessionError::Io)
        })?;
    }
    let file = sw_actors::confine(me.kind, &folder, path).map_err(|refused| {
        marks::path_refused(&refused);
        CallError::Api(SessionError::PathRefused)
    })?;
    if !file.is_file() {
        return Err(CallError::Api(SessionError::NotFound));
    }
    Ok(file)
}

/// The tape's name: the file's, cut to the length a tape name takes.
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
