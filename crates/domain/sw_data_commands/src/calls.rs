//! `data.call_module`: a menu entry that calls its module (DATA-26), as the gate judges it and as it runs.
//!
//! What the module says of its effect can only make the app ask more. An outbound, a destructive or an unknown one asks the person
//! each time, whoever calls: no rule, no grant and no earlier yes covers it. For anyone but a person a module that has the network
//! counts as outbound, whatever it says. The command looks at all of that again as it runs, on the files of the module that the
//! gate judged, and makes the person's yes in [agreed] alone.

#![cfg_attr(
    target_arch = "wasm32",
    expect(dead_code, reason = "a browser calls no module, so nothing asks what was clicked")
)]

mod judged;
#[cfg(not(target_arch = "wasm32"))]
mod run;

pub use judged::{judged, named};
pub(crate) use judged::{ruled, shown};

use crate::entries;
use crate::host::{DataHost, DataSession};
use crate::steps::stands;
use crate::tried::Tried;
use eventfull_call_api::ClickedOwned;
use eventfull_call_host::CallOff;
use eventfull_module_api::ColumnOwned;
use eventfull_time::{Tick, TickSpan};
use std::sync::Arc;
use sw_api_types::{DataRefOwned, RoleOwned, TimeRange, TrackRef};
use sw_data_api::{EntryKindOwned, ModuleCallAnswerOwned, ModuleCallErrorOwned, ModuleClickedOwned, NewModuleCallOwned};
use sw_data_jobs::Stands;
use sw_module_entries::clicked;
use sw_scripts::ScriptedSession;
use sw_session_api::JobId;
use sw_step_tries::said;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_tape::TrackDefOwned;

/// The command that calls a module.
pub const CALLING: &str = "data.call_module";

/// What a command on a call answers.
type Reply<T> = Result<T, CallError<ModuleCallErrorOwned>>;

/// Refuses a call that cannot be made, for `why`.
fn off(why: &str) -> CallError<ModuleCallErrorOwned> {
    CallError::Api(ModuleCallErrorOwned::Off { why: said(why) })
}

/// Refuses a call for the reason of its contract.
#[expect(clippy::needless_pass_by_value, reason = "it is what map_err takes")]
fn call_off(why: CallOff) -> CallError<ModuleCallErrorOwned> {
    off(&why.to_string())
}

/// Calls a module for the caller of `cx`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn call_module(process: &Arc<impl DataHost>, cx: &CallContext, new: NewModuleCallOwned) -> Reply<ModuleCallAnswerOwned> {
    answer(run::call_module(process, cx, new).await?)
}

/// A browser starts no program.
#[cfg(target_arch = "wasm32")]
pub(crate) async fn call_module(
    _process: &Arc<impl DataHost>,
    _cx: &CallContext,
    _new: NewModuleCallOwned,
) -> Reply<ModuleCallAnswerOwned> {
    Err(off("a browser starts no program: use the app on a PC"))
}

/// What came of the call that runs as `job`.
pub(crate) fn module_called(process: &impl DataHost, cx: &CallContext, job: JobId) -> Reply<ModuleCallAnswerOwned> {
    answer(stands(process, cx, job, ModuleCallErrorOwned::UnknownCall)?)
}

/// Where a call stands, as its commands answer it.
fn answer(stands: Stands<Tried>) -> Reply<ModuleCallAnswerOwned> {
    match stands {
        Stands::Working(job, done) => Ok(ModuleCallAnswerOwned::Working { job, done }),
        Stands::Came(Tried::Called(outcome)) => outcome.map(|says_done| ModuleCallAnswerOwned::Done { says_done }).map_err(CallError::Api),
        Stands::Came(Tried::BrokeOff) => {
            let says_reason = said("the work of the app on the call broke off");
            Err(CallError::Api(ModuleCallErrorOwned::Unsure { says_reason }))
        }
        // the areas of steps and recipes answer those
        Stands::Came(Tried::Step(_) | Tried::Recipe(_)) => Err(CallError::Api(ModuleCallErrorOwned::UnknownCall)),
    }
}

/// What the module is told of `on`, which the caller of `cx` clicked in `session`: no name of it.
async fn clicked_on(
    process: &Arc<impl DataHost>,
    cx: &CallContext,
    session: &impl DataSession,
    on: ModuleClickedOwned,
) -> Reply<ClickedOwned> {
    match on {
        ModuleClickedOwned::Nothing => Ok(ClickedOwned::Nothing),
        ModuleClickedOwned::Lane { track } => Ok(clicked::on_lane(&definition(session, track)?)),
        ModuleClickedOwned::Selection { track, range } => span(session, track, range),
        ModuleClickedOwned::Table { at } => table(process, cx, at).await,
        ModuleClickedOwned::Device { role } => device(&**process, &role),
        ModuleClickedOwned::Unknown(_) => Err(off("this version of the app does not know what was clicked")),
    }
}

/// The definition of `track` in `session`.
fn definition(session: &impl DataSession, track: TrackRef) -> Reply<TrackDefOwned> {
    let run = session.tapes().captures().store().described(track.run);
    let def = run.map_err(|error| off(&error.to_string()))?.track_by_id(track.track).cloned();
    def.ok_or_else(|| off("the project has no such track"))
}

fn span(session: &impl DataSession, track: TrackRef, range: TimeRange) -> Reply<ClickedOwned> {
    let def = definition(session, track)?;
    let selected = TickSpan::new(Tick(range.start.raw()), Tick(range.end.raw())).ok_or_else(|| off("the span ends before it starts"))?;
    let captures = session.tapes().captures().clone();
    clicked::on_span(&def, selected, captures.clock()).map_err(call_off)
}

/// The columns and the count of rows of the table `at`, read as `data.describe` reads them for the caller of `cx`.
async fn table(process: &Arc<impl DataHost>, cx: &CallContext, at: DataRefOwned) -> Reply<ClickedOwned> {
    let mut columns = Vec::new();
    let mut from = None;
    loop {
        let told = entries::describe(process, cx, at.clone(), from).await;
        let told = told.map_err(|error| error.map_api(|why| ModuleCallErrorOwned::Off { why: said(&why.to_string()) }))?;
        let EntryKindOwned::Table { rows, .. } = told.info.kind else {
            return Err(off("it is no table"));
        };
        let column = |info: &sw_data_api::ColumnInfoOwned| ColumnOwned {
            name: info.column.name.0.to_string(),
            unit: info.column.unit.to_string(),
        };
        columns.extend(told.columns.iter().map(column));
        // a page moves on, or it is the last
        match told.next.filter(|next| from.is_none_or(|from| *next > from)) {
            Some(next) => from = Some(next),
            None => return Ok(ClickedOwned::Table { columns, rows: Some(rows.get()) }),
        }
    }
}

/// The API that the device under `role` speaks.
fn device(process: &impl DataHost, role: &RoleOwned) -> Reply<ClickedOwned> {
    let api = process.device_api(role.0.as_str()).ok_or_else(|| off("no device is connected under this role"))?;
    let name = api.crate_name(api.root.crate_idx.0).map_err(|error| off(&error.to_string()))?;
    let wire = api.wire.ok_or_else(|| off("the device does not say which version of its API it speaks"))?;
    Ok(ClickedOwned::Device { api: name.to_owned(), wire })
}
