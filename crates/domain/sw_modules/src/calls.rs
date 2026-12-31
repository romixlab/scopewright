//! A module that a menu entry calls (DATA-26): a program the person allowed, started for each call and ended after it.

#[cfg(not(target_arch = "wasm32"))]
use crate::{StartedBy, Stopping};
#[cfg(not(target_arch = "wasm32"))]
use core::fmt;
#[cfg(not(target_arch = "wasm32"))]
use eventfull_call_api::CallDoneOwned;
use eventfull_call_api::ClickedOwned;
use eventfull_call_host::{CallOff, Ready};
#[cfg(not(target_arch = "wasm32"))]
use eventfull_call_host::{Agreed, CallFailed};
use eventfull_module_api::{Effect, EntryOwned, RunsOwned};
use eventfull_module_host::ModuleFile;
#[cfg(not(target_arch = "wasm32"))]
use eventfull_module_host::ShownReport;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;

/// A call to make: who asks, when it is to stop, what is sent and who hears of its progress.
#[cfg(not(target_arch = "wasm32"))]
pub struct CallRun<'a> {
    /// For whom.
    pub by: StartedBy,
    /// Whether it is to stop, asked again and again while it runs.
    pub stopping: Stopping,
    /// The call. It is sent once and used up by that.
    pub agreed: Agreed,
    /// Told a few times a second what the module reports, fit to be shown.
    pub on_report: &'a mut dyn FnMut(ShownReport),
}

/// Why a call has no good answer. Its text is one a person can read.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub enum CallUndone {
    /// Nothing was started: the program is not allowed, was withdrawn or changed, or too many run.
    NotStarted(crate::StartError),
    /// Scopewright withdrew the program while it worked, so it was ended: a part may be done.
    Withdrawn,
    /// The work of the app on the call broke off.
    Lost(crate::StartError),
    /// What the app's side of the call says.
    Failed(CallFailed),
}

#[cfg(not(target_arch = "wasm32"))]
impl fmt::Display for CallUndone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted(cause) => write!(f, "nothing was done: {cause}"),
            Self::Withdrawn => f.write_str(
                "Scopewright withdrew the program while it worked, and it was ended: nobody knows how far the call got, and it is \
                 not sent again",
            ),
            Self::Lost(cause) => {
                write!(f, "the work on the call broke off ({cause}): nobody knows how far it got, and it is not sent again")
            }
            Self::Failed(cause) => cause.fmt(f),
        }
    }
}

// the text of each cause is in this one's already
#[cfg(not(target_arch = "wasm32"))]
impl core::error::Error for CallUndone {}

#[cfg(not(target_arch = "wasm32"))]
type Make = dyn Fn(CallRun<'_>) -> Result<CallDoneOwned, CallUndone> + Send + Sync;

/// A module in use that menu entries call. The app has none of its own, and a browser starts none.
#[derive(Clone)]
pub struct CallModule {
    /// Its files, as they were read when it came into use. What it says of itself comes from outside: show it as such.
    pub file: ModuleFile,
    /// Whether the person gave it the network: what it is sent may leave this PC.
    pub has_network: bool,
    #[cfg(not(target_arch = "wasm32"))]
    make: Arc<Make>,
}

impl CallModule {
    /// The allowed program of `file`; `make` makes one call: it starts the program, sends the call once and ends the program.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn program(
        file: ModuleFile,
        has_network: bool,
        make: impl Fn(CallRun<'_>) -> Result<CallDoneOwned, CallUndone> + Send + Sync + 'static,
    ) -> Self {
        Self { file, has_network, make: Arc::new(make) }
    }

    /// Its id.
    pub fn id(&self) -> &str {
        &self.file.shape.module
    }

    /// Its menu entry `entry`, where that calls it.
    pub fn entry(&self, entry: &str) -> Option<&EntryOwned> {
        let is_it = |one: &&EntryOwned| one.id == entry && matches!(one.runs, RunsOwned::Call { .. });
        self.file.shape.entries.iter().find(is_it)
    }

    /// The call of its menu entry `entry` for what was `clicked`, checked.
    ///
    /// # Errors
    ///
    /// Why it can't be made.
    pub fn ready(&self, entry: &str, clicked: ClickedOwned) -> Result<Ready, CallOff> {
        Ready::of(&self.file, entry, clicked)
    }

    /// Makes one call. It is never made again, whatever comes of it.
    ///
    /// It waits for the program: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// [CallUndone]. Nothing is left running.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn call(&self, run: CallRun<'_>) -> Result<CallDoneOwned, CallUndone> {
        (self.make)(run)
    }
}

/// The effect to act on for a call whose module states `stated`: its word can only make it stricter. One this version does not
/// know is the strictest, and a module that the person gave the network may send what it is given.
pub const fn called_effect(stated: Effect, has_network: bool) -> Effect {
    match stated.known() {
        Effect::Read | Effect::Edit if has_network => Effect::Outbound,
        known => known,
    }
}

#[cfg(test)]
mod tests {
    use super::called_effect;
    use eventfull_module_api::Effect;

    #[test]
    fn the_word_of_a_module_makes_its_call_stricter_and_never_milder() {
        let newer = Effect::Newer(1_000_000);
        for (stated, alone, with_network) in [
            (Effect::Read, Effect::Read, Effect::Outbound),
            (Effect::Edit, Effect::Edit, Effect::Outbound),
            (Effect::Outbound, Effect::Outbound, Effect::Outbound),
            (Effect::Destructive, Effect::Destructive, Effect::Destructive),
            (newer, Effect::Destructive, Effect::Destructive),
        ] {
            assert_eq!(called_effect(stated, false), alone, "{stated:?}");
            assert_eq!(called_effect(stated, true), with_network, "{stated:?}");
        }
    }
}
