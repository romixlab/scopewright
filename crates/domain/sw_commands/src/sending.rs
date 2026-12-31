//! The calls that may give data of this PC to a program with the network: an export, a try or a run of steps, and the start
//! of a program over a track. The gate judges what the program may as the call comes; it may have got the network before the
//! call runs, so the command looks again at what the gate judged.

use crate::gate::BindingKey;
use crate::process::Process;
use crate::program_starts;
use std::borrow::Cow;
use sw_api_types::Effects;
pub(crate) use sw_calls::{SENDS_NOW, carried};
use sw_data_commands::calls::{self, CALLING};
use sw_data_commands::steps::{self as data_steps, TRYING};
use sw_export_programs::Export;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// Why an export ends whose instruction files no person allowed.
const NOT_ALLOWED: &str = "a person must allow a file that agents follow as instructions";

/// Whether the call at `path` may start a program with the data: it always finds what let it run.
pub(crate) fn is_checked(path: &str) -> bool {
    path == TRYING || program_starts::is_one(path) || sw_data_commands::recipes::is_one(path) || sw_export_programs::starts_programs(path)
}

/// What tells the leave of a call at `path`, judged by `effects`, from that of one that sends nothing away.
pub(crate) fn mark(path: &str, effects: Effects) -> &'static [u8] {
    carried(is_checked(path) && effects.contains(Effects::OUTBOUND))
}

/// What the call at `path` starts by its arguments as text, `args`: the module of a try or a call, the format of an export, the
/// program of an analysis. `None` for any other call.
pub(crate) fn named<'a>(path: &str, args: impl FnOnce() -> Option<Cow<'a, str>>) -> Option<String> {
    if path == TRYING {
        args().and_then(|args| data_steps::named(&args))
    } else if path == CALLING {
        args().and_then(|args| calls::named(&args))
    } else if program_starts::is_one(path) {
        args().and_then(|args| program_starts::named(&args))
    } else if sw_export_programs::starts_programs(path) {
        args().and_then(|args| sw_export_programs::format_named(&args))
    } else {
        None
    }
}

/// Takes what let the caller of `cx` run `export`, also where that goes no further, so that no later call finds it.
///
/// # Errors
///
/// The gate judged it as one that keeps the data here, or as one that writes none of its instruction files.
pub(crate) fn let_run(process: &Process, cx: &CallContext, export: &Export<'_>) -> Result<(), Error> {
    let key = BindingKey::of(cx, Access::Call, export.path).with_module(export.format);
    let left = locked(&process.bindings).take_like(&key, carried(export.sends), export.instructions);
    if export.sends && !left.as_ref().is_some_and(|left| left.carries(carried(true))) {
        return Err(Error::denied(SENDS_NOW.to_owned()));
    }
    if !export.instructions.is_empty() && !left.is_some_and(|left| left.allows(export.instructions)) {
        return Err(Error::denied(NOT_ALLOWED.to_owned()));
    }
    Ok(())
}
