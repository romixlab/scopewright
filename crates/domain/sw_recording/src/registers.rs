//! `session.inputs.watch_register` and `unwatch`: a register read on a timer, recorded as a source (I2C-6).
//!
//! [watch] starts a timer of [crate::timers] and has it recorded at once. A timer runs as long as its source is
//! recorded: whatever ends the recording ends it.

use crate::host::RecordHost;
use crate::record::{self, record};
use crate::state::timers::{Starting, Timer};
use crate::stop::stop_source;
use crate::timers::forget_ended;
use std::sync::Arc;
use sw_actors::ProjectKey;
use sw_api_types::{LookupError, SOURCE_PATH_MAX, SourceRefOwned};
use sw_capture_api::{RecordErrorOwned, RecordOntoOwned, RecordSpecOwned};
use sw_i2c::control::BusRequest;
use sw_i2c::watch::TimedRegister;
use sw_regmap::ChipMap;
use sw_regmap::addresses::{ADDRESS_MAX, ADDRESS_MIN};
use sw_session::Stopped;
use sw_session_api::{ChangeKind, SessionError, WATCH_EVERY_MAX, WATCH_EVERY_MIN, WATCHES_MAX};
use sw_session_host::calls::{invalid, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

// The limits of the command are those of the bus's file, so a timer that ran can be kept in it.
const _: () = {
    use sw_i2c::bench;
    use sw_session_api::WATCH_NAME_MAX;
    assert!(bench::TIMERS_MAX == WATCHES_MAX, "as many timers");
    assert!(bench::EVERY_MIN.get() == WATCH_EVERY_MIN.get(), "the same shortest time");
    assert!(bench::EVERY_MAX.get() == WATCH_EVERY_MAX.get(), "the same longest time");
    assert!(sw_regmap::NAME_MAX == WATCH_NAME_MAX, "the same longest name");
};

/// What a timer that cannot start as its device is away says.
const AWAY: &str = "the device of this bus is not connected";

/// What `watch_register` is asked for, beside the map.
pub(crate) struct Asked<'a> {
    pub(crate) bus: &'a SourceRefOwned,
    pub(crate) address: u8,
    pub(crate) register: &'a str,
    pub(crate) every: Millis<u32>,
}

/// Starts the reads of the register `asked` for, as `map` tells it, and their recording in `of`, the caller's project
/// and its session; gives the source. For a register that is read already only the time changes.
///
/// # Errors
///
/// When an argument is wrong, the bus or its device is not there, its timers are too many, or the recording does not
/// start.
pub(crate) async fn watch<H: RecordHost>(
    process: &Arc<H>,
    cx: &CallContext,
    of: &(ProjectKey, Arc<H::Session>),
    map: &ChipMap,
    asked: &Asked<'_>,
) -> Result<SourceRefOwned, CallError<SessionError>> {
    let mut timer = timer(of.0, map, asked)?;
    let source = timer.source.clone();
    forget_ended(&**process);
    let timers = &process.inputs().registers.timers;
    let is_read = locked(timers).change(&timer)?;
    if is_read {
        process.note(ChangeKind::Sources);
        return Ok(source);
    }
    timer.method = method_of(&**process, asked.bus, &timer.form.request())?;
    let id = locked(timers).add(timer)?;
    let starting = Starting { timers: timers.clone(), id };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source.clone()]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    record(process, cx, of, record::Asked::of(&*of.1, spec)).await.map_err(not_recorded)?;
    if !starting.began() {
        stop_source(&**process, &*of.1, source, Stopped::Asked);
        return Err(wrong_state("the timer was stopped while it started"));
    }
    process.note(ChangeKind::Sources);
    Ok(source)
}

/// Stops the reads of `source` in `of`, the caller's project and its session, and its recording; what was recorded
/// stays.
///
/// # Errors
///
/// When the project has no such timer.
pub(crate) fn unwatch<H: RecordHost>(
    process: &H,
    of: &(ProjectKey, Arc<H::Session>),
    source: &SourceRefOwned,
) -> Result<(), CallError<SessionError>> {
    forget_ended(process);
    let timers = &process.inputs().registers.timers;
    let is_this = |timer: &Timer| timer.project == of.0 && timer.source == *source;
    if !locked(timers).all.iter().any(is_this) {
        return Err(unknown(LookupError::UnknownSource));
    }
    // the recording first: a stream that ends by itself is waited for
    stop_source(process, &*of.1, source.clone(), Stopped::Asked);
    locked(timers).remove(is_this);
    process.note(ChangeKind::Sources);
    Ok(())
}

/// The timer that `asked` starts in `project`, its method not known yet.
fn timer(project: ProjectKey, map: &ChipMap, asked: &Asked<'_>) -> Result<Timer, CallError<SessionError>> {
    if !(ADDRESS_MIN..=ADDRESS_MAX).contains(&asked.address) {
        return Err(invalid(1, "no chip has this address"));
    }
    if !(WATCH_EVERY_MIN..=WATCH_EVERY_MAX).contains(&asked.every) {
        return Err(invalid(4, "the time between two reads is 10 ms to 1 h"));
    }
    let register = map.named(asked.register).ok_or_else(|| invalid(3, "the map has no such register"))?;
    let form = TimedRegister::new(map, register, asked.address).ok_or_else(|| invalid(1, "no chip has this address"))?;
    let bus = asked.bus.path.as_str().to_owned();
    let Ok(path) = MaxLen::<String, SOURCE_PATH_MAX>::new(form.source_path(&bus)) else {
        return Err(invalid(3, "the name of its lane is too long"));
    };
    Ok(Timer {
        id: 0,
        project,
        source: SourceRefOwned { role: asked.bus.role.clone(), path },
        bus,
        method: Vec::new(),
        form,
        every: asked.every,
        is_starting: true,
        waits: None,
    })
}

/// The path of the method of `bus` that `request` calls.
fn method_of<H: RecordHost>(process: &H, bus: &SourceRefOwned, request: &BusRequest) -> Result<Vec<u32>, CallError<SessionError>> {
    let slots = process.devices().mounted();
    let slot = slots.iter().find(|(role, _)| role == bus.role.0.as_str());
    let (_, slot) = slot.ok_or_else(|| unknown(LookupError::UnknownRole))?;
    let api = slot.backend().and_then(|backend| backend.api()).ok_or_else(|| wrong_state(AWAY))?;
    let at = sw_tree::Path::parse(bus.path.as_str(), &api).ok();
    at.and_then(|at| sw_i2c::named_path(&api, &at.wire(), request.method()))
        .ok_or_else(|| unknown(LookupError::UnknownSource))
}

fn unknown(lookup: LookupError) -> CallError<SessionError> {
    CallError::Api(SessionError::Lookup { lookup })
}

/// The answer of `watch_register` whose recording failed with `error`.
fn not_recorded(error: CallError<RecordErrorOwned>) -> CallError<SessionError> {
    match error.into_api() {
        Ok(error) => wrong_state(&error.to_string()),
        Err(error) => error.into(),
    }
}
