//! `capture.create_tracks`, `append` and `finish`: tracks filled by a script or an agent (SCR-1). Each call that makes
//! tracks opens a run of its own, listed on its tape by an entry of the caller; the items are those of a script
//! ([sw_items::script::ScriptItemOwned]), so the timeline, the table and the search tell them like any other.

use crate::edits::{Args, Made};
use crate::memory::{Room, room_for};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_actors_api::ActorInfoOwned;
use sw_api_types::{ActorId, ActorKind, EntryRef, LookupError, SessionTime, TAPE_NAME_MAX, TapeRun, TrackRef};
use sw_capture_api::{Appended, CaptureError, MADE_OPEN_MAX, MADE_TRACKS_MAX, MadeItemOwned, NewTrackOwned, NewTracksOwned};
use sw_session::{
    AddedBy, ItemError, Joins, MadeError, MadePayload, MadeRun, MadeSamples, NewMade, SampleValues, Tape, TapeError, Tapes, Unfit, Unmade,
};
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_track_reads::too_many;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// What a command of made tracks answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// Made tracks leave one part in this many of the session's RAM limit free, for what is recorded beside them and for
/// the summaries and indexes the store writes with its pieces.
const FREE_PART: u64 = 8;

impl Made for MadeRun {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

/// Makes `tracks` on one run and answers a reference to each, in order.
pub(crate) fn create(process: &Arc<Process>, cx: &CallContext, tracks: &NewTracksOwned) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    let new = tracks.tracks.iter().zip(1..).map(|(track, nth)| new_made(track, nth)).collect::<Reply<Vec<_>>>()?;
    make_run(process, cx, (tracks.tape.as_ref(), &new))
}

/// Makes the tracks `new` on one run of the tape named `tape` and answers a reference to each, in order.
pub(crate) fn make_run(
    process: &Arc<Process>,
    cx: &CallContext,
    (tape, new): (Option<&MaxLen<String, TAPE_NAME_MAX>>, &[NewMade]),
) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    if new.is_empty() {
        return Err(invalid(0, "no track is named"));
    }
    if tape.is_some_and(|name| name.trim().is_empty()) {
        return Err(invalid(0, "a tape name is not blank"));
    }
    let make = |tapes: &mut Tapes, by: sw_session::Editor<'_>| {
        let joins = joins(tapes, tape);
        tapes.make_tracks(by, joins, new, MADE_OPEN_MAX)
    };
    let session = process.session(cx)?;
    let made = session.edit(cx, Args::FIRST, make, refused)?;
    // the caller may have left before the run was there to end
    end_left(&session);
    let refs = made.tracks.iter().map(|track| TrackRef { run: made.at.run, track: *track }).collect();
    Ok(MaxLen::new(refs).expect("one for each track asked for"))
}

/// Appends `items` to `track`: none when one does not fit the track, or all of them the session's memory.
pub(crate) fn append(process: &Arc<Process>, cx: &CallContext, track: TrackRef, items: &[MadeItemOwned]) -> Reply<Appended> {
    let session = process.session(cx)?;
    let caller = crate::actors::caller(&session.actors, cx)?;
    let actor = caller.id;
    let (shape, unit) = {
        let tapes = session.tapes();
        let made = tapes.made_track(track, actor).map_err(answer)?;
        made.takes_told().map_err(answer)?;
        (made.shape(), made.unit().to_owned())
    };
    // The items are read without the lock of the tapes, which checks the actor and the order again.
    let payloads = sw_session::payloads(items, shape, &unit).map_err(|unmade| unmade_answer(unmade, 1))?;
    append_payloads(&session, &caller, track, &payloads)
}

/// Appends the items `payloads` of `caller` to `track` of `session`: none when one does not fit the track.
pub(crate) fn append_payloads(session: &Session, caller: &ActorInfoOwned, track: TrackRef, payloads: &[MadePayload]) -> Reply<Appended> {
    fits(session, MadePayload::size(payloads))?;
    let added = (added_by(caller.kind), locked(&session.limits).added_max);
    let held = session
        .change_tapes(|tapes| tapes.append_made((track, caller.id), added, payloads))
        .map_err(answer)?;
    Ok(Appended { track, items: held })
}

/// Appends `values`, in the unit of the series `track`, from `at` or from where its samples end: all or none.
pub(crate) fn append_samples(
    process: &Arc<Process>,
    cx: &CallContext,
    track: TrackRef,
    (values, at): (&[f64], Option<SessionTime>),
) -> Reply<Appended> {
    if let Some(nth) = values.iter().position(|value| !value.is_finite()) {
        return Err(invalid(1, &format!("value {nth} (from 0) is no finite number: `at` leaves a gap")));
    }
    append_values(process, cx, track, &MadeSamples { values: SampleValues::Numbers(values), at })
}

/// Appends `samples` to the series `track`: all or none.
pub(crate) fn append_values(process: &Arc<Process>, cx: &CallContext, track: TrackRef, samples: &MadeSamples<'_>) -> Reply<Appended> {
    let session = process.session(cx)?;
    let caller = crate::actors::caller(&session.actors, cx)?;
    fits(&session, samples.size())?;
    let added = (added_by(caller.kind), locked(&session.limits).added_max);
    let held = session
        .change_tapes(|tapes| tapes.append_samples((track, caller.id), added, samples))
        .map_err(answer)?;
    Ok(Appended { track, items: held })
}

/// Ends the run `run` of tracks the caller made.
pub(crate) fn finish(process: &Arc<Process>, cx: &CallContext, run: TapeRun) -> Reply<()> {
    let session = process.session(cx)?;
    let actor = caller(&session, cx)?;
    let now = session.clock.now();
    session.change_tapes(|tapes| tapes.finish_made(run, actor, now)).map_err(answer)
}

/// Ends the runs of `session` whose actor left.
///
/// The actors are listed under the lock of the tapes: an older list would end the run of one that arrived meanwhile.
/// The actors never call back while they hold their own lock.
pub(crate) fn end_left(session: &Session) {
    let now = session.clock.now();
    session.change_tapes(|tapes| {
        let connected: Vec<ActorId> = session.actors.list().iter().map(|actor| actor.id).collect();
        tapes.finish_made_of_left(&connected, now);
    });
}

/// Refuses `size` more bytes that leave less than one part in [FREE_PART] of `session`'s RAM limit free. A session that writes
/// a file, or drops its oldest data, takes them; [Tapes::count_added] bounds what it takes in all.
fn fits(session: &Session, size: Count<Byte, u64>) -> Reply<()> {
    let memory_max = session.tapes().captures().memory_max();
    let free = memory_max.map_or(0, |max| max.get() / FREE_PART);
    match room_for(session, Bytes::new(size.get().saturating_add(free))) {
        Room::Fits => Ok(()),
        Room::Spill => Err(Error::unavailable("the session's memory is nearly full: save the project, or spill it to disk").into()),
        Room::Full(_) => Err(Error::unavailable("the session's memory is nearly full, and it has no disk to go on").into()),
    }
}

/// The actor that calls.
fn caller(session: &Session, cx: &CallContext) -> Reply<ActorId> {
    Ok(crate::actors::caller(&session.actors, cx)?.id)
}

/// Whose use of the limit of what is added the calls of an actor of `kind` are told as.
pub(crate) fn added_by(kind: ActorKind) -> AddedBy {
    match kind {
        ActorKind::Agent => AddedBy::Agents,
        ActorKind::Person | ActorKind::Tool | ActorKind::Unknown(_) => AddedBy::Scripts,
    }
}

/// The tape named `name`, one to make when none has that name; the gathering tape without a name.
fn joins(tapes: &Tapes, name: Option<&MaxLen<String, TAPE_NAME_MAX>>) -> Joins {
    let Some(name) = name else { return Joins::Gathering };
    let named = tapes.list().iter().find(|tape| tape.name() == name);
    named.map_or_else(|| Joins::Own(Some(name.clone())), |tape: &Tape| Joins::Tape(tape.id()))
}

/// The answer to tracks not made for `error`, where the area has one.
fn refused(error: &ItemError) -> Option<CaptureError> {
    match error {
        ItemError::Tape(TapeError::TooManyOpen { max } | TapeError::TooMany { max } | TapeError::Full { max }) => Some(too_many(*max)),
        ItemError::Tape(TapeError::Unknown) => Some(CaptureError::Lookup { lookup: LookupError::UnknownTape }),
        _ => None,
    }
}

/// The answer to items or samples that do not go on the track for `unfit`.
fn unfit_answer(unfit: Unfit) -> CallError<CaptureError> {
    match unfit {
        Unfit::OutOfOrder => CallError::Api(CaptureError::OutOfOrder),
        Unfit::NoSpans | Unfit::Backward => CallError::Api(CaptureError::WrongValue),
        Unfit::IsSeries | Unfit::NotSeries | Unfit::IsLevels | Unfit::NotLevels | Unfit::IsFrames | Unfit::NotFrames => {
            invalid(0, &unfit.to_string())
        }
        Unfit::PartOfSample(_) | Unfit::PastSingle => invalid(1, &unfit.to_string()),
        Unfit::PastClock => invalid(2, &unfit.to_string()),
    }
}

/// The answer to items not appended, or a run not finished, for `error`.
pub(crate) fn answer(error: MadeError) -> CallError<CaptureError> {
    match error {
        MadeError::NotMade => CallError::Api(CaptureError::NotMade),
        MadeError::NotOwner => Error::denied(error.to_string()).into(),
        MadeError::Unfit(unfit) => unfit_answer(unfit),
        MadeError::Full(_) => Error::unavailable(error.to_string()).into(),
        MadeError::Store { .. } | MadeError::Tape(_) => {
            let cause = core::error::Error::source(&error).map(|cause| format!(": {cause}")).unwrap_or_default();
            Error::internal(format!("{error}{cause}")).into()
        }
    }
}

/// `track` as the session makes it; a refusal names it as track `nth` of the call, from 1.
fn new_made(track: &NewTrackOwned, nth: u32) -> Reply<NewMade> {
    sw_session::new_made(track).map_err(|unmade| not_made(unmade, nth))
}

/// The answer to track `nth` of the call, from 1, which is not made for `unmade`.
pub(crate) fn not_made(unmade: Unmade, nth: u32) -> CallError<CaptureError> {
    match unmade {
        Unmade::Why(why) => invalid(0, &format!("track {nth}: {why}")),
        unmade => unmade_answer(unmade, 0),
    }
}

/// The answer to a track not made, or items not taken, for `unmade`, told in argument `arg` of the call.
fn unmade_answer(unmade: Unmade, arg: u8) -> CallError<CaptureError> {
    match unmade {
        Unmade::Why(why) => invalid(arg, &why),
        Unmade::NotPaced => CallError::Api(CaptureError::NotPaced),
        Unmade::BadPeriod => CallError::Api(CaptureError::BadPeriod),
        Unmade::WrongValue => CallError::Api(CaptureError::WrongValue),
        Unmade::Internal(error) => Error::internal(error).into(),
    }
}
