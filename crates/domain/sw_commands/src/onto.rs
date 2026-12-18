//! `session.tapes.open_file_onto`, `session.tapes.file_time` and `session.tapes.remove_file_run` (FILE-4): a sound file
//! placed onto the track of an earlier one, so recordings of several experiments lie on one lane.
//! `session.tapes.onto_tracks` lists the tracks a file can go onto, so an import asks where before it reads (FILE-5).
//!
//! The new run joins the tape of the track's run and writes its samples under the earlier file's name, so they land
//! on the same track; the store shows it there over its own span, the runs below showing around it. Any rate fits,
//! as each run keeps its own grid; another channel count is refused. Its samples are stored as the track stores
//! its own, converted where the file holds another type: the store shows a run of another element as missing. It
//! starts right after the track's end, at a time asked, or at the time the file says it was made, as `file_time`
//! reads it.

use crate::file::{Kind, kind};
use crate::lock::locked;
use crate::process::Process;
use crate::sound::{self, Layer, Placing};
use crate::state::Session;
use crate::{calls, memory};
use std::sync::Arc;
use sw_api_types::{ActorId, SessionTime, TAPE_NAME_MAX, TrackRef};
use sw_session_api::{FileOpened, FileTime, FileTimeSource, ONTO_TRACKS_MAX, OntoStart, OntoTrackOwned, SessionError, Spill};
use sw_sound::{MadeSource, SoundRead as _, Stored, TrackSound};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The command's path, the job's.
const COMMAND: &str = "session.tapes.open_file_onto";

/// Opens the sound file at `path` onto track `track`: see the module.
pub(crate) fn open(
    process: &Process,
    cx: &CallContext,
    path: &str,
    (track, start, spill): (TrackRef, OntoStart, Spill),
) -> Reply<FileOpened> {
    if kind(path) != Some(Kind::Sound) {
        return Err(CallError::Api(SessionError::NotOpenable));
    }
    let session = process.session(cx);
    let mut found = sound::find(process, cx, path)?;
    let target = target(&session, track)?;
    let channels = found.sound.info().channels.get();
    if channels != target.channels {
        return Err(CallError::Api(SessionError::OtherChannels { track: target.channels, file: channels }));
    }
    if let Some(bytes) = sw_sound::stored_bytes(&found.sound, target.stored) {
        found.bytes = bytes;
    }
    let asks = found.bytes >= locked(&process.tape_settings).import_spill_bytes;
    if spill == Spill::Ask && asks && memory::can_spill(&session) {
        return Ok(FileOpened::SpillAsked { bytes: found.bytes });
    }
    let at = target.start(start, &session, &found.file)?;
    let layer = Layer {
        tape: target.tape,
        track: track.track,
        file: target.file,
        stored: target.stored,
    };
    sound::read(process, cx, found, (at, Placing::Layer(layer), spill), COMMAND).map(FileOpened::Sound)
}

/// When the sound file at `path` says it was made, on the caller's session's clock.
pub(crate) fn file_time(process: &Process, cx: &CallContext, path: &str) -> Reply<FileTime> {
    let file = sound::sound_file(process, cx, path)?;
    made(&process.session(cx), &file)
}

/// The sound tracks of the caller's session, oldest first, that the sound file at `path` can be placed onto, each
/// with why `open` would refuse it there; at most [ONTO_TRACKS_MAX].
pub(crate) fn tracks(process: &Process, cx: &CallContext, path: &str) -> Reply<MaxLen<Vec<OntoTrackOwned>, ONTO_TRACKS_MAX>> {
    if kind(path) != Some(Kind::Sound) {
        return Err(CallError::Api(SessionError::NotOpenable));
    }
    let channels = sound::find(process, cx, path)?.sound.info().channels.get();
    let session = process.session(cx);
    let firsts: Vec<TrackRef> = {
        let tapes = session.tapes();
        let store = tapes.captures().store();
        let runs = tapes.list().iter().flat_map(|tape| tape.runs());
        let sounds = runs.filter_map(|run| {
            Some(TrackRef {
                run: run.id(),
                track: sw_sound::sound_track(store, run.id()).ok()??.0,
            })
        });
        let mut firsts: Vec<TrackRef> = Vec::new();
        for track in sounds {
            if !firsts.iter().any(|first| first.track == track.track) {
                firsts.push(track);
            }
        }
        firsts
    };
    let listed = firsts.into_iter().take(ONTO_TRACKS_MAX).filter_map(|track| {
        let target = target(&session, track).ok()?;
        let refused = (target.channels != channels).then_some(SessionError::OtherChannels { track: target.channels, file: channels });
        Some(OntoTrackOwned { track, name: target.file, end: target.end, refused })
    });
    Ok(MaxLen::new(listed.collect()).expect("taken to ONTO_TRACKS_MAX"))
}

/// Removes run `run` of a file from the caller's session, `actor`, and the parts of the analyses that read it; a result
/// that read one of those goes with it (TL-244).
pub(crate) fn remove(process: &Process, (cx, actor): (&CallContext, ActorId), run: sw_api_types::RunId) -> Reply<()> {
    let session = process.session(cx);
    session.change_tapes(|tapes| tapes.remove_file_run(run)).map_err(|error| match error {
        sw_session::TapeError::Unknown => CallError::Api(SessionError::NotFileRun),
        other => calls::tape_error(other),
    })?;
    sw_jobs::drop_of_runs(&*session, &[run]);
    sw_jobs::fill(&session, actor);
    Ok(())
}

/// The track a file is placed onto, as the session holds it.
struct Target {
    /// The tape of its run.
    tape: sw_api_types::TapeId,
    /// The name of the file that wrote it.
    file: MaxLen<String, TAPE_NAME_MAX>,
    /// Its channels.
    channels: u16,
    /// How it stores a sample.
    stored: Stored,
    /// The end of the last run on it.
    end: SessionTime,
}

impl Target {
    /// Where a file `file` placed onto it from `start` begins, on `session`'s clock.
    fn start(&self, start: OntoStart, session: &Session, file: &std::path::Path) -> Reply<SessionTime> {
        match start {
            OntoStart::Append => Ok(self.end),
            OntoStart::At(at) => Ok(at),
            OntoStart::FileTime => Ok(made(session, file)?.at),
            OntoStart::Unknown(_) => Err(calls::invalid(2, "a start of a later version")),
        }
    }
}

/// The sound track `track` of a file in `session`, its channels and where the last run on it ends.
fn target(session: &Arc<Session>, track: TrackRef) -> Reply<Target> {
    let tapes = session.tapes();
    let store = tapes.captures().store();
    let not_sound = || CallError::Api(SessionError::NotSound);
    let unknown = || CallError::Api(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTrack });
    let (tape, _) = tapes.run(track.run).ok_or_else(unknown)?;
    let (id, file) = sw_sound::sound_track(store, track.run).map_err(|e| sound::refused(&e))?.ok_or_else(not_sound)?;
    if id != track.track {
        return Err(not_sound());
    }
    let sound = TrackSound::open(Arc::clone(store), track.run, track.track).map_err(|e| sound::refused(&e))?;
    let on_track = |run: &&sw_session::Run| sw_sound::sound_track(store, run.id()).ok().flatten().is_some_and(|(on, _)| on == id);
    let runs = tapes.list().iter().flat_map(|tape| tape.runs());
    let end = runs.filter(on_track).filter_map(sw_session::Run::end).max().ok_or_else(not_sound)?;
    let file = MaxLen::new(calls::cut(&file, TAPE_NAME_MAX).to_owned()).expect("cut to TAPE_NAME_MAX");
    Ok(Target {
        tape: tape.id(),
        file,
        channels: sound.info().channels.get(),
        stored: sound.stored(),
        end,
    })
}

/// When the file at `file` says it was made, on `session`'s clock.
fn made(session: &Session, file: &std::path::Path) -> Reply<FileTime> {
    let (utc, source) = sw_sound::made(file).ok_or(CallError::Api(SessionError::Io))?;
    let at = sound::on_session(utc, session.clock.wall_zero()).ok_or(CallError::Api(SessionError::Io))?;
    let source = match source {
        MadeSource::Bext => FileTimeSource::Bext,
        MadeSource::ListInfo => FileTimeSource::ListInfo,
        MadeSource::FlacTag => FileTimeSource::FlacTag,
        MadeSource::Modified => FileTimeSource::Modified,
    };
    Ok(FileTime { at, source })
}
