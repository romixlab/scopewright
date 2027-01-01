//! Copies between the project and this PC, each a job.

use crate::files::{Unfinished, start};
use crate::filled::{Reply, TABLE_TASK, changed, writes_as};
use crate::host::{DataHost, DataSession};
use crate::kept_on_pc::needed;
use crate::leaves;
use crate::leaves::{KEEPING_ON_PC, TAKING_FROM_PC};
use core::ops::ControlFlow;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorKind, DataPathOwned, DataRefOwned};
use sw_calls::caller;
use sw_data::seen::Each;
use sw_data::tables::Maker;
use sw_data_api::{DataError, PathError};
use sw_data_jobs::JobSession;
use sw_jobs::Stop;
use sw_places::{Keeping, NotCopied, Room, TakenScript, TakingIn};
use sw_script_api::ScriptsError;
use sw_scripts::ScriptedSession;
use sw_scripts::{Over, ScriptsArea, Taken};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Permille};

/// The commands, and what their jobs say they do.
const KEEPING: (&str, &str) = (KEEPING_ON_PC, "copying to this PC");
const TAKING: (&str, &str) = (TAKING_FROM_PC, "copying into the project");

/// Who writes in the project of `session`, and what a run of theirs says.
fn maker(session: &impl DataSession, (actor, kind): (ActorId, ActorKind)) -> Maker {
    Maker {
        by: writes_as(session, actor, kind),
        record: sw_capture::run_record(),
    }
}

/// Tells how far a job is, and hears whether it goes on.
fn going<'a>(stop: &'a Stop, tell: &'a dyn Fn(Permille<u16>)) -> impl FnMut(Permille<u16>) -> ControlFlow<()> + 'a {
    move |done| {
        tell(done);
        if stop.asked() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

fn unfinished(not: NotCopied) -> Unfinished {
    match not {
        NotCopied::Stopped => Unfinished::Stopped,
        not @ NotCopied::Refused { .. } => Unfinished::Failed(not.to_string()),
    }
}

pub(crate) async fn keep_on_pc(process: &impl DataHost, cx: &CallContext, paths: Vec<DataPathOwned>, replace: bool) -> Reply<JobId> {
    let (session, me) = (process.session_of(cx)?, caller(process.actors(), cx)?);
    let places = needed(process)?;
    // a person's drive may be smaller than what stays free of the project's
    let keep = if me.kind == ActorKind::Person {
        Bytes::new(0)
    } else {
        locked(process.settings()).settings_of(session.id()).data.keep_free
    };
    let (drives, library) = (process.desk().drives(), places.folder().to_owned());
    let room = Room {
        keep,
        free: Arc::new(move || drives(&library).ok().map(Bytes::new)),
    };
    let (store, placement) = {
        let tapes = session.tapes();
        (Arc::clone(tapes.captures().store()), tapes.captures().placement())
    };
    let look = move || {
        let paths: Vec<&str> = paths.iter().map(|path| path.0.as_str()).collect();
        Keeping::new(&places, &store, &paths, replace)
    };
    let keeping = blocking(&**session.tasks(), TABLE_TASK, look).await?.map_err(CallError::Api)?;
    if me.kind != ActorKind::Person && leaves::leave_of(process, cx, KEEPING_ON_PC, (Some(&keeping.mark()), &[])).is_none() {
        return Err(leaves::changed());
    }
    let maker = maker(&*session, (me.id, me.kind));
    let everywhere = process.sessions();
    let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
        let shift = |clock| placement.shift(clock).map(|shift| shift.0);
        let written = keeping.write((&maker, &room), &shift, &mut going(stop, tell)).map_err(unfinished);
        // also after a stop: what was copied before it stays
        everywhere.iter().for_each(|session| session.tell(ChangeKind::Data));
        written
    };
    start(&session, KEEPING, (me.id, None), work)
}

pub(crate) async fn take_from_pc(
    process: &Arc<impl DataHost>,
    cx: &CallContext,
    entries: Vec<DataRefOwned>,
    replace: bool,
) -> Reply<JobId> {
    let (session, me) = (process.session_of(cx)?, caller(process.actors(), cx)?);
    let (taking, scripts) = looked_at(&**process, cx, &*session, me.kind, (entries, replace)).await?;
    if !scripts.is_empty() {
        let put = ScriptsArea::new(process).take_in(cx, &scripts, replace).await;
        put.map_err(|error| error.map_api(script_error))?;
    }
    let room = Room {
        keep: locked(process.settings()).settings_of(session.id()).data.keep_free,
        free: {
            let of = Arc::clone(&session);
            Arc::new(move || of.free())
        },
    };
    let (maker, of) = (maker(&*session, (me.id, me.kind)), Arc::clone(&session));
    let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
        let listed = |path: &str| changed(&*of, path);
        taking.write((&maker, &room), &listed, &mut going(stop, tell)).map_err(unfinished)
    };
    start(&session, TAKING, (me.id, None), work)
}

/// The `entries` on their way into the project of `session`, and the scripts among them. For a caller who is no person they take,
/// with `replace`, the place of what the call was let run on alone.
async fn looked_at(
    process: &impl DataHost,
    cx: &CallContext,
    session: &impl DataSession,
    kind: ActorKind,
    (entries, replace): (Vec<DataRefOwned>, bool),
) -> Reply<(TakingIn, Vec<Taken>)> {
    let places = needed(process)?;
    let store = Arc::clone(session.tapes().captures().store());
    // one that names no entry takes no place
    let is_held = takes_places(kind, &entries, replace) && leaves::is_held(process);
    let look = move || {
        let (taking, scripts) = TakingIn::new(&places, &store, &entries, replace)?;
        let paths: Vec<&str> = entries.iter().map(|entry| entry.path.0.as_str()).collect();
        // after the scripts there were read: a mark the person was shown means those
        let seen = is_held.then(|| Each::at(&store, &paths));
        Ok((taking.held_to(seen.clone()), scripts, seen.map(|seen| seen.mark)))
    };
    let (taking, scripts, seen) = blocking(&**session.tasks(), TABLE_TASK, look).await?.map_err(CallError::Api)?;
    let is_let = |seen| leaves::leave_of(process, cx, TAKING_FROM_PC, (Some(seen), &[])).is_some();
    if !seen.as_ref().is_none_or(is_let) {
        return Err(leaves::changed());
    }
    let taken = |script| taken(script, is_held);
    let scripts = scripts.into_iter().map(taken).collect::<Result<Vec<_>, _>>().map_err(CallError::Api)?;
    Ok((taking, scripts))
}

/// Whether a caller of this `kind`, who is no person, may take the place of something with `entries`.
fn takes_places(kind: ActorKind, entries: &[DataRefOwned], replace: bool) -> bool {
    replace && kind != ActorKind::Person && !entries.is_empty()
}

/// `script` as the scripts of a project take it, for the place of the one there alone where it `is_held` to that.
fn taken(script: TakenScript, is_held: bool) -> Result<Taken, DataError> {
    Ok(Taken {
        name: MaxLen::new(script.name).map_err(|_name| DataError::Path { why: PathError::Malformed })?,
        used_as: script.used_as,
        text: MaxLen::new(script.text).map_err(|_text| DataError::Damaged)?,
        over: if is_held { Over::Only(script.over) } else { Over::Any },
    })
}

/// Why the project takes a script not in, as a command on data answers it.
fn script_error(error: ScriptsError) -> DataError {
    match error {
        ScriptsError::Lookup { lookup } => DataError::Lookup { lookup },
        ScriptsError::Limit { limit } => DataError::Limit { limit },
        ScriptsError::NameTaken => DataError::Path { why: PathError::Taken },
        ScriptsError::Changed { .. } => DataError::Path { why: PathError::Changed },
        _ => DataError::Damaged,
    }
}
