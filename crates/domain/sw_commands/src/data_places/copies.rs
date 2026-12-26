//! Copies between the project and this PC, each a job.

use super::pc::needed;
use crate::actors::caller;
use crate::data_files::{Unfinished, start};
use crate::data_tables::{Reply, TABLE_TASK, changed, free, writes_as};
use crate::process::Process;
use crate::state::Session;
use core::ops::ControlFlow;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorKind, DataPathOwned, DataRefOwned};
use sw_data::tables::Maker;
use sw_data_api::{DataError, PathError};
use sw_jobs::Stop;
use sw_places::{Keeping, NotCopied, Room, TakenScript, TakingIn};
use sw_script_api::ScriptsError;
use sw_scripts::{ScriptsArea, Taken};
use sw_session_api::{ChangeKind, JobId};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Permille};

/// The commands, and what their jobs say they do.
const KEEPING: (&str, &str) = ("data.keep_on_pc", "copying to this PC");
const TAKING: (&str, &str) = ("data.take_from_pc", "copying into the project");

/// Who writes in the project of `session`, and what a run of theirs says.
fn maker(session: &Session, (actor, kind): (ActorId, ActorKind)) -> Maker {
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

pub(crate) async fn keep_on_pc(process: &Process, cx: &CallContext, paths: Vec<DataPathOwned>, replace: bool) -> Reply<JobId> {
    let (session, me) = (process.session(cx)?, caller(&process.actors, cx)?);
    let places = needed(process)?;
    // a person's drive may be smaller than what stays free of the project's
    let keep = if me.kind == ActorKind::Person {
        Bytes::new(0)
    } else {
        locked(&process.settings).settings_of(session.id).data.keep_free
    };
    let (drives, library) = (Arc::clone(&locked(&process.drives)), places.folder().to_owned());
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
    let keeping = blocking(&*session.tasks, TABLE_TASK, look).await?.map_err(CallError::Api)?;
    let maker = maker(&session, (me.id, me.kind));
    let everywhere = process.sessions();
    let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
        let shift = |clock| placement.shift(clock).map(|shift| shift.0);
        let written = keeping.write((&maker, &room), &shift, &mut going(stop, tell)).map_err(unfinished);
        // also after a stop: what was copied before it stays
        everywhere.iter().for_each(|session| session.note(ChangeKind::Data));
        written
    };
    start(&session, KEEPING, (me.id, None), work)
}

pub(crate) async fn take_from_pc(process: &Arc<Process>, cx: &CallContext, entries: Vec<DataRefOwned>, replace: bool) -> Reply<JobId> {
    let (session, me) = (process.session(cx)?, caller(&process.actors, cx)?);
    let places = needed(process)?;
    let store = Arc::clone(session.tapes().captures().store());
    let look = move || TakingIn::new(&places, &store, &entries, replace);
    let (taking, scripts) = blocking(&*session.tasks, TABLE_TASK, look).await?.map_err(CallError::Api)?;
    let scripts = scripts.into_iter().map(taken).collect::<Result<Vec<_>, _>>().map_err(CallError::Api)?;
    if !scripts.is_empty() {
        let put = ScriptsArea::new(process).take_in(cx, &scripts, replace).await;
        put.map_err(|error| error.map_api(script_error))?;
    }
    let room = Room {
        keep: locked(&process.settings).settings_of(session.id).data.keep_free,
        free: {
            let of = Arc::clone(&session);
            Arc::new(move || free(&of))
        },
    };
    let (maker, of) = (maker(&session, (me.id, me.kind)), Arc::clone(&session));
    let work = move |stop: &Stop, tell: &dyn Fn(Permille<u16>)| {
        let listed = |path: &str| changed(&of, path);
        taking.write((&maker, &room), &listed, &mut going(stop, tell)).map_err(unfinished)
    };
    start(&session, TAKING, (me.id, None), work)
}

/// `script` as the scripts of a project take it.
fn taken(script: TakenScript) -> Result<Taken, DataError> {
    Ok(Taken {
        name: MaxLen::new(script.name).map_err(|_name| DataError::Path { why: PathError::Malformed })?,
        used_as: script.used_as,
        text: MaxLen::new(script.text).map_err(|_text| DataError::Damaged)?,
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
