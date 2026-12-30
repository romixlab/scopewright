//! `session.tapes.open_file_onto`, `session.tapes.file_time` and `session.tapes.remove_file_run` (FILE-4): a sound file
//! placed onto the track of an earlier one, so recordings of several experiments lie on one lane.
//! `session.tapes.onto_tracks` lists the tracks a file can go onto, so an import asks where before it reads (FILE-5).
//!
//! The new run joins the tape of the track's run and writes its samples under the earlier file's name, so they land
//! on the same track; the store shows it there over its own span, the runs below showing around it. Any rate fits,
//! as each run keeps its own grid; another channel count is refused. Every run on a track stores the same type, as
//! the store shows a run of another element as missing; no sample loses a bit (FILE-10). The file and the track go to
//! the narrowest type that holds both: a file of a wider type has the job write every run the track shows anew as it.
//! It starts right after the track's end, at a time asked, or at the time the file says it was made, as `file_time`
//! reads it.

use crate::file::{Kind, kind};
use crate::reading::Rewrite;
use crate::sound::{self, Found, Layer, Placing, Start};
use crate::{SoundHost, SoundSession};
use std::sync::Arc;
use sw_api_types::{ActorId, LookupError, SessionTime, TAPE_NAME_MAX, TrackId, TrackRef};
use sw_jobs::Host as _;
use sw_session::{ItemError, TapeError};
use sw_session_api::{
    ChangeKind, FileOpened, FileTime, FileTimeSource, ONTO_TRACKS_MAX, OntoStart, OntoTrackOwned, SampleType, SessionError, Spill, Widening,
};
use sw_session_host::calls;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_sound::{MadeSource, SoundError, SoundRead as _, Stored, TrackSound};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Nanos};

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The command's path, the job's.
const COMMAND: &str = "session.tapes.open_file_onto";

/// Opens the sound file at `path` onto track `track`: see the module.
pub fn open<H: SoundHost>(
    process: &H,
    cx: &CallContext,
    path: &str,
    (track, start, spill): (TrackRef, OntoStart, Spill),
) -> Reply<FileOpened> {
    if kind(path) != Some(Kind::Sound) {
        return Err(CallError::Api(SessionError::NotOpenable));
    }
    let session = process.session(cx)?;
    let mut found = sound::find(process, cx, path)?;
    let target = target(&session, track)?;
    let layer = layer(&*session, (track.track, &target), &found)?;
    found.bytes = found.sound.bytes_as(layer.stored).unwrap_or(found.bytes);
    let needed = Bytes::new(found.bytes.get().saturating_add(layer.rewritten.get()));
    if spill == Spill::Ask && asks_to_spill(process, &session, needed) {
        return Ok(FileOpened::SpillAsked { bytes: needed });
    }
    let at = target.start(start, &*session, &found)?;
    let who = session.who(cx)?;
    sound::read(process, (&session, who), found, (at, Placing::Layer(layer), spill), COMMAND).map(FileOpened::Sound)
}

/// How the file `found` lies on track `track`, which `target` tells of, and which runs of it are written anew for that.
/// Refused where their channels differ.
fn layer<S: SoundSession>(session: &S, (track, target): (TrackId, &Target), found: &Found) -> Reply<Layer> {
    let channels = found.sound.shape().channels.get();
    if channels != target.channels {
        return Err(CallError::Api(SessionError::OtherChannels { track: target.channels, file: channels }));
    }
    let (stored, rewrites) = widened(session, (track, target.stored), found.sound.stored())?;
    let rewritten = bytes_as(&rewrites, stored);
    Ok(Layer {
        tape: target.tape,
        track,
        file: target.file.clone(),
        stored,
        rewrites,
        rewritten,
    })
}

/// Whether `needed` bytes more in memory are enough to ask whether `session` goes to disk first.
fn asks_to_spill<H: SoundHost>(process: &H, session: &H::Session, needed: Bytes) -> bool {
    let is_large = needed >= locked(process.tape_settings()).import_spill_bytes;
    is_large && session.can_spill()
}

/// When the sound file at `path` says it was made, on the caller's session's clock; `None` when it holds no date.
pub fn file_time<H: SoundHost>(process: &H, cx: &CallContext, path: &str) -> Reply<Option<FileTime>> {
    let session = process.session(cx)?;
    // a file that is no sound still has the time it was last modified
    let (modified, said) = match sound::find(process, cx, path) {
        Ok(found) => (found.modified, found.sound.made()),
        Err(CallError::Api(SessionError::NotSound)) => (sw_sound::modified(&sound::sound_file(process, cx, path)?), None),
        Err(error) => return Err(error),
    };
    let made = made_at(&*session, modified, said)?;
    Ok(made.map(|(at, source)| FileTime { at, source: told(source) }))
}

/// The sound tracks of the caller's session, oldest first, that the sound file at `path` can be placed onto, each
/// with why `open` would refuse it there; at most [ONTO_TRACKS_MAX].
pub fn tracks<H: SoundHost>(process: &H, cx: &CallContext, path: &str) -> Reply<MaxLen<Vec<OntoTrackOwned>, ONTO_TRACKS_MAX>> {
    if kind(path) != Some(Kind::Sound) {
        return Err(CallError::Api(SessionError::NotOpenable));
    }
    let found = sound::find(process, cx, path)?;
    let (channels, file) = (found.sound.shape().channels.get(), found.sound.stored());
    let session = process.session(cx)?;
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
        let widens = widening(&*session, (track.track, target.stored), file).ok()?;
        Some(OntoTrackOwned { track, name: target.file, end: target.end, refused, widens })
    });
    Ok(MaxLen::new(listed.collect()).expect("taken to ONTO_TRACKS_MAX"))
}

/// Removes run `run` of a file from the caller's session, `actor`, as one entry that an undo takes back, and the parts of the analyses that read it; a result
/// that read one of those goes with it (TL-244).
pub fn remove<H: SoundHost>(process: &H, (cx, actor): (&CallContext, ActorId), run: sw_api_types::RunId) -> Reply<()> {
    let session = process.session(cx)?;
    let who = session.who(cx)?;
    let removed = session.edit_as(&who, |tapes, by| tapes.remove_file_run(by, run)).map_err(|error| match error {
        ItemError::Tape(TapeError::Unknown) => CallError::Api(SessionError::NotFileRun),
        ItemError::Tape(other) => calls::tape_error(other),
        other => CallError::from(Error::internal(other.to_string())),
    })?;
    if let Some(entry) = removed {
        session.note(ChangeKind::Entry(entry));
    }
    sw_jobs::drop_of_runs(&*session, &[run]);
    sw_jobs::fill(&session, actor);
    Ok(())
}

/// The runs track `track` of `session` shows, oldest first, to write anew where a file placed onto it widens it
/// (FILE-10).
fn rewrites<S: SoundSession>(session: &S, track: TrackId) -> Reply<Vec<Rewrite>> {
    let tapes = session.tapes();
    let store = tapes.captures().store();
    let shown = store.snapshot().map_err(|e| sound::refused(&SoundError::Store(e)))?;
    let unknown = || CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownTrack });
    let rewrite = |layer: &sw_api_types::eventfull_core::Layer| {
        let (_, run) = tapes.run(layer.run).ok_or_else(unknown)?;
        let sound = TrackSound::open(tapes.captures(), layer.run, track).map_err(|e| sound::refused(&e))?;
        let described = store.described(layer.run).map_err(|e| sound::refused(&SoundError::Store(e)))?;
        let source = described.run.as_ref().and_then(sw_sound::source_of);
        let source = source.map(|source| sw_sound::source_item(&source)).transpose();
        let source = source.map_err(|e| Error::internal(e.to_string()))?;
        Ok(Rewrite {
            run: layer.run,
            sound,
            start: run.start(),
            source,
            layer: layer.range.is_some(),
        })
    };
    shown.layers(track).iter().map(rewrite).collect()
}

/// How a file stored as `file` placed onto track `track`, stored as `stored`, widens it: `None` when it does not.
fn widening<S: SoundSession>(session: &S, (track, stored): (TrackId, Stored), file: Stored) -> Reply<Option<Widening>> {
    let (to, rewrites) = widened(session, (track, stored), file)?;
    if to == stored {
        return Ok(None);
    }
    let runs = u32::try_from(rewrites.len()).expect("2^32 layers of a track would not fit in memory");
    let to_type = match to {
        Stored::I16 => SampleType::Int16,
        Stored::I32 => SampleType::Int32,
        Stored::F32 => SampleType::Float32,
        Stored::F64 => SampleType::Float64,
    };
    Ok(Some(Widening {
        to: to_type,
        runs: Count::new(runs),
        bytes: Count::new(bytes_as(&rewrites, to).get()),
    }))
}

/// How a file stored as `file` placed onto track `track`, stored as `stored`, stores its samples, and the runs the
/// track shows to write anew that way: none where the file fits the track. The type holds every run's too, so a track
/// whose runs differ still loses no bit (FILE-10).
fn widened<S: SoundSession>(session: &S, (track, stored): (TrackId, Stored), file: Stored) -> Reply<(Stored, Vec<Rewrite>)> {
    let to = file.holding(stored);
    if to == stored {
        return Ok((to, Vec::new()));
    }
    let rewrites = rewrites(session, track)?;
    let to = rewrites.iter().fold(to, |to, rewrite| to.holding(rewrite.sound.stored()));
    Ok((to, rewrites))
}

/// Bytes the runs of `rewrites` take written anew as `stored`.
fn bytes_as(rewrites: &[Rewrite], stored: Stored) -> Bytes {
    Bytes::new(rewrites.iter().fold(0, |sum, rewrite| sum.saturating_add(rewrite.sound.bytes_as(stored).get())))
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
    /// Where the file `found` placed onto it from `start` begins, on `session`'s clock, and what dates its run there.
    fn start<S: SoundSession>(&self, start: OntoStart, session: &S, found: &Found) -> Reply<Start> {
        match start {
            OntoStart::Append => Ok(Start::undated(self.end)),
            OntoStart::At(at) => Ok(Start::undated(at)),
            OntoStart::FileTime => {
                let (at, source) = made_at(session, found.modified, found.sound.made())?.ok_or(CallError::Api(SessionError::Undated))?;
                Ok(Start { at, dated: Some(sound::file_date(source)) })
            }
            OntoStart::Unknown(_) => Err(calls::invalid(2, "a start of a later version")),
        }
    }
}

/// The sound track `track` of a file in `session`, its channels and where the last run on it ends.
fn target<S: SoundSession>(session: &Arc<S>, track: TrackRef) -> Reply<Target> {
    let tapes = session.tapes();
    let store = tapes.captures().store();
    let not_sound = || CallError::Api(SessionError::NotSound);
    let unknown = || CallError::Api(SessionError::Lookup { lookup: sw_api_types::LookupError::UnknownTrack });
    let (tape, _) = tapes.run(track.run).ok_or_else(unknown)?;
    let on_run = sw_sound::sound_tracks(store, track.run).map_err(|e| sound::refused(&e))?;
    let (_, file) = on_run.into_iter().find(|(id, _)| *id == track.track).ok_or_else(not_sound)?;
    let sound = TrackSound::open(tapes.captures(), track.run, track.track).map_err(|e| sound::refused(&e))?;
    let on_track =
        |run: &&sw_session::Run| sw_sound::sound_tracks(store, run.id()).is_ok_and(|on| on.iter().any(|(id, _)| *id == track.track));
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

/// What says when a file was made, as the API names it.
fn told(source: MadeSource) -> FileTimeSource {
    match source {
        MadeSource::Bext => FileTimeSource::Bext,
        MadeSource::ListInfo => FileTimeSource::ListInfo,
        MadeSource::FlacTag => FileTimeSource::FlacTag,
        MadeSource::Modified => FileTimeSource::Modified,
    }
}

/// When a file was made, on `session`'s clock, and what says so: what it `said` itself, else the time it was last
/// `modified`; `None` when it holds no date.
fn made_at<S: SoundSession>(
    session: &S,
    modified: Option<Nanos<i64>>,
    said: Option<(Nanos<i64>, MadeSource)>,
) -> Reply<Option<(SessionTime, MadeSource)>> {
    let made = said.or_else(|| modified.map(|at| (at, MadeSource::Modified)));
    let Some((utc, source)) = made else {
        return Ok(None);
    };
    let at = sound::on_session(utc, session.clock().wall_zero()).ok_or(CallError::Api(SessionError::Io))?;
    Ok(Some((at, source)))
}
