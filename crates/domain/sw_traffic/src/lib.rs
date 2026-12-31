//! Live traffic of this PC in a recording (NET-8).
//!
//! [Traffic] lists what can be captured, tells how the capture of a session stands, and starts one: it opens the helper with
//! rights for what the person agreed to, hands its bytes to the source of a module program, and puts the run that comes out
//! among those of the recording. The packets are never logged.

#[cfg(not(target_arch = "wasm32"))]
mod capture;
#[cfg(not(target_arch = "wasm32"))]
mod helper;
mod list;
mod pc;
#[cfg(not(target_arch = "wasm32"))]
mod take;
pub mod words;

#[cfg(not(target_arch = "wasm32"))]
pub use capture::{Of, programs, settings};
pub use pc::{Pc, ThisPc};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionId;
use sw_traffic_api::{TrafficErrorOwned, TrafficRunOwned};
use ww_api::prelude::MaxLen;

/// Sessions whose last end is remembered. The oldest goes first.
#[cfg(not(target_arch = "wasm32"))]
const ENDS_MAX: usize = 64;

/// An answer of the area.
pub type Reply<T> = Result<T, wire_weaver::call::CallError<TrafficErrorOwned>>;

/// The settings of a program that makes packets of a capture.
pub struct TrafficSettings {
    /// Its settings groups.
    pub groups: Vec<eventfull_module_api::SettingsGroupOwned>,
    /// The group and the field that name what is captured: the app fills it.
    pub sources: (String, String),
}

/// The captures of the app: at most one in each session.
pub struct Traffic {
    pc: Mutex<Arc<dyn Pc>>,
    now: Arc<Mutex<Now>>,
}

/// How the captures stand, by the number of their session.
#[derive(Default)]
struct Now {
    runs: BTreeMap<u32, TrafficRunOwned>,
    /// Why the last one ended by itself.
    ends: BTreeMap<u32, String>,
}

impl Traffic {
    /// Captures of `pc`.
    pub fn new(pc: Arc<dyn Pc>) -> Self {
        Self { pc: Mutex::new(pc), now: Arc::default() }
    }

    /// The PC that is captured.
    pub(crate) fn pc(&self) -> Arc<dyn Pc> {
        Arc::clone(&self.pc.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Captures `pc` from now on, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_instead(&self, pc: Arc<dyn Pc>) {
        *self.pc.lock().unwrap_or_else(PoisonError::into_inner) = pc;
    }

    /// The capture that runs in `session`.
    pub fn running(&self, session: SessionId) -> Option<TrafficRunOwned> {
        held(&self.now).runs.get(&session.0).cloned()
    }

    /// Why the last capture of `session` ended by itself.
    pub fn ended(&self, session: SessionId) -> Option<String> {
        held(&self.now).ends.get(&session.0).cloned()
    }
}

impl Default for Traffic {
    fn default() -> Self {
        Self::new(Arc::new(ThisPc))
    }
}

/// Nothing panics while it is held.
fn held(now: &Mutex<Now>) -> MutexGuard<'_, Now> {
    now.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `text` as an answer holds it, cut where it is longer.
pub(crate) fn cut<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(sw_actors::clipped(text, MAX)).expect("it was cut to fit")
}
