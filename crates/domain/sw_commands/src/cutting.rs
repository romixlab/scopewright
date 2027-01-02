//! What a call that ends a recording was judged on: the gate leaves it with the call, and the command looks again as it cuts. A
//! recording that began in between is not cut, and the caller asks again (PLAT-8, DEV-27).

use crate::process::Process;
use crate::state::Session;
use crate::working::denied;
use sw_api_types::TapeRun;
use sw_calls::{BindingKey, Leave};
use sw_recording::cuts::BEGAN;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The recording that `session` runs, as [Saw] compares it; empty while none runs.
pub(crate) fn run_mark(session: &Session) -> Vec<u8> {
    run_of(sw_recording::record::running(session)).unwrap_or_default()
}

/// The devices under `roles`, which other projects record, as [saw_roles] reads them.
pub(crate) fn roles_mark(roles: &[String]) -> Vec<u8> {
    roles.join("\n").into_bytes()
}

/// `run` in the bytes of a mark.
fn run_of(run: Option<TapeRun>) -> Option<Vec<u8>> {
    run.map(|TapeRun { tape, run }| format!("{tape:?} {run:?}").into_bytes())
}

/// The roles that the gate saw other projects record as it let run the call at `path` of the caller of `cx`; `None` for a call
/// past no gate.
pub(crate) fn saw_roles(process: &Process, cx: &CallContext, path: &str) -> Option<Vec<String>> {
    let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    let (Leave::Given(binding) | Leave::Other(binding)) = leave else {
        return None;
    };
    let roles = String::from_utf8_lossy(&binding.payload);
    Some(roles.lines().map(str::to_owned).collect())
}

/// The recording that the gate saw as it let a call run.
#[derive(Debug)]
pub(crate) struct Saw(Option<Vec<u8>>);

impl Saw {
    /// For a call past no gate: it cuts whatever runs.
    pub(crate) const ANY: Self = Self(None);

    /// The recording of `mark`, as [run_mark] gave it.
    pub(crate) const fn run(mark: Vec<u8>) -> Self {
        Self(Some(mark))
    }

    /// Whether the call may cut `now`, the recording that runs as it does.
    ///
    /// # Errors
    ///
    /// That recording began since the call was judged.
    pub(crate) fn lets(&self, now: Option<TapeRun>) -> Result<(), Error> {
        match (&self.0, run_of(now)) {
            (Some(seen), Some(now)) if *seen != now => Err(denied(BEGAN)),
            _ => Ok(()),
        }
    }
}
