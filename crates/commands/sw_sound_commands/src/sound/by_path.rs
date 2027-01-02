//! A sound file found by its path, looked at by its reader and opened (FILE-2, AI-9): what a page, which opens no files by path,
//! does not have.

use super::{Found, NOT_OPENED, Placing, Reply, Start, read};
use crate::reading::Readers;
use crate::{SoundHost, SoundSession as _, marks};
use std::path::{Path, PathBuf};
use sw_api_types::SessionTime;
use sw_capture::Tick;
use sw_data::import::{ImportError, ModuleFault, ReadAs};
use sw_imports::SourceFile;
use sw_items::tape::FileDate;
use sw_paths::Folders;
use sw_session_api::{OpenedFile, SessionError, Spill};
use sw_sound::{MadeSource, SoundError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Nanos;

/// Opens the sound file at `path` as a run of the caller's session, from `start` or else from now, on the gathering
/// tape or on a tape of its own when `own_tape`: a job reads it.
pub fn open<H: SoundHost>(process: &H, cx: &CallContext, path: &str, (start, own_tape): (Option<SessionTime>, bool)) -> Reply<OpenedFile> {
    let session = process.session(cx)?;
    let found = find(process, cx, path)?;
    let start = Start::undated(start.unwrap_or_else(|| session.clock().now()));
    let placing = if own_tape { Placing::OwnTape } else { Placing::Gathering };
    let who = session.who(cx)?;
    read(process, (&session, who), found, (start, placing, Spill::Later), "session.tapes.open_sound")
}

/// Finds the sound file `path` names for the caller and has its reader look at it. It waits for the reader's process.
pub(crate) fn find<H: SoundHost>(process: &H, cx: &CallContext, path: &str) -> Reply<Found> {
    let file = sound_file(process, cx, path)?;
    let mut source = SourceFile::open(&file).map_err(|error| not_read(&ImportError::Source(error)))?;
    let Readers { importer, in_use } = process.readers();
    // the app's own reader of sound files has no settings
    let read_as = ReadAs { reader: sw_imports::sound_reader(), settings: Vec::new() };
    let looked = importer.look(&in_use, &mut source, &read_as);
    let looked = looked.map_err(|error| not_read(&error))?;
    Found::of(source, read_as, looked, sw_sound::modified(&file)).map_err(|error| refused(&error))
}

/// Where `found` starts without a time asked: the time its own header says it was made (a Broadcast WAV's `bext`
/// origination), dated so, else now, undated (FILE-3, FILE-13).
pub(crate) fn made_or_now<H: SoundHost>(process: &H, cx: &CallContext, found: &Found) -> Result<Start, Error> {
    let session = process.session(cx)?;
    let made = found.sound.made().filter(|(_, source)| *source == MadeSource::Bext);
    Ok(match made.and_then(|(at, _)| on_session(at, session.clock().wall_zero())) {
        Some(at) => Start { at, dated: Some(FileDate::Bext) },
        None => Start::undated(session.clock().now()),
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
pub(crate) fn sound_file<H: SoundHost>(process: &H, cx: &CallContext, path: &str) -> Reply<PathBuf> {
    named_file(process, cx, |folders| folder_of(folders, process.actors().reach(), path), path)
}

/// The folder where the relative `path` of a sound is looked up for a caller who is no person: the sounds folder, or the
/// projects folder where only that one holds the file. What is only for the person there counts as not there.
pub fn folder_of(folders: &Folders, reach: sw_actors::Reach, path: &str) -> PathBuf {
    let found = |folder: &Path| {
        let file = sw_actors::confine(sw_api_types::ActorKind::Agent, (reach, sw_actors::Access::Read), folder, path).ok()?;
        file.is_file().then_some(file)
    };
    let (sounds, projects) = (folders.sounds(), folders.projects());
    if found(&sounds).is_some() {
        return sounds;
    }
    let is_open_to_agents = |file: PathBuf| !sw_export_programs::is_the_persons(folders, &file).unwrap_or(true);
    if found(&projects).is_some_and(is_open_to_agents) {
        projects
    } else {
        sounds
    }
}

/// The file `path` names for the caller: a person's as given, an agent's as its reach allows a read, from its `folder` on.
pub fn named_file<H: SoundHost>(process: &H, cx: &CallContext, folder: impl FnOnce(&Folders) -> PathBuf, path: &str) -> Reply<PathBuf> {
    let me = process
        .actors()
        .me(sw_session_host::calls::connection(cx))
        .map_err(|e| Error::denied(e.to_string()))?;
    let folders = process.sound_folders();
    let folder = folders.as_ref().map_or_else(PathBuf::new, folder);
    let reach = process.actors().reach();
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
    let is_closed = folders.is_some_and(|folders| sw_export_programs::closed(&folders, &file));
    if me.kind != sw_api_types::ActorKind::Person && is_closed {
        return Err(CallError::Api(SessionError::PathRefused));
    }
    let file = process.given(cx, path, file).ok_or(CallError::Api(SessionError::PathRefused))?;
    if !file.is_file() {
        return Err(CallError::Api(SessionError::NotFound));
    }
    Ok(file)
}

/// The answer to a sound file that its reader did not look at to its end: it is no sound, it is not there to read, or the
/// reader itself is at fault.
pub(crate) fn not_read(error: &ImportError) -> CallError<SessionError> {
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
