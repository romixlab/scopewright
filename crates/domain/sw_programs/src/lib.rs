//! The module programs of this PC, of every contract (DATA-14, FILE-15): the folders they lie in, which of them the person
//! allowed and what for, and the start and end of one.
//!
//! - A program lies in a folder of its own in `modules` beside the app or in the person's `Scopewright` folder, or it is
//!   named `scopewright-NAME` in a folder of PATH that nobody else can write to (DATA-24). Nothing else says so: a program
//!   that comes another way ends up there too. To be found starts none.
//! - What the person allowed is one file of the app's own folder for this, for the programs of every contract. No command
//!   writes it, allows a program or takes a path into one of these folders ([closed]): only the app's window does, by a
//!   `PersonsAct`.
//! - A program signed by Scopewright is allowed without a question (DATA-23), until the person turns it off there. The keys are
//!   those of the build, given by the app ([Programs::trust]).
//! - A program that Scopewright withdrew does not start, and one that runs is ended, until the person allows it by hand after
//!   they read why. The list of them is signed; it comes with the app ([Programs::carry_withdrawn]) and with each update check
//!   ([Programs::refresh_withdrawn]).
//! - The person is asked about each thing a program does: one that was allowed for exports and also reads files is asked about
//!   again before it reads one.
//! - Each piece of work has a program of its own, started for it and ended after it. The programs run on a runtime with
//!   threads of its own, so a caller may wait on any thread but a window's.
//!
//! A browser starts no program: there only the app's own modules are in use.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use sw_modules::InUse;
use sw_session_host::lock::locked;

#[cfg(not(target_arch = "wasm32"))]
mod agreed;
#[cfg(not(target_arch = "wasm32"))]
mod called;
#[cfg(not(target_arch = "wasm32"))]
mod change;
#[cfg(not(target_arch = "wasm32"))]
mod held;
#[cfg(not(target_arch = "wasm32"))]
mod judge;
#[cfg(not(target_arch = "wasm32"))]
mod known;
#[cfg(not(target_arch = "wasm32"))]
mod on_path;
#[cfg(not(target_arch = "wasm32"))]
mod places;
#[cfg(not(target_arch = "wasm32"))]
mod seen;
#[cfg(not(target_arch = "wasm32"))]
mod served;
#[cfg(not(target_arch = "wasm32"))]
mod signed;
#[cfg(not(target_arch = "wasm32"))]
mod start;
#[cfg(not(target_arch = "wasm32"))]
mod switched;
#[cfg(not(target_arch = "wasm32"))]
mod takes;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;
#[cfg(not(target_arch = "wasm32"))]
mod turned;
#[cfg(not(target_arch = "wasm32"))]
mod withdrawals;
#[cfg(not(target_arch = "wasm32"))]
mod withdrawn;
mod words;
#[cfg(not(target_arch = "wasm32"))]
mod work;

#[cfg(not(target_arch = "wasm32"))]
pub use held::{Candidate, ExportSide, ProgramList};
#[cfg(not(target_arch = "wasm32"))]
pub use judge::{APP, Place, ProgramRow, WorkRow};
#[cfg(not(target_arch = "wasm32"))]
pub use known::Withdrawn;
#[cfg(not(target_arch = "wasm32"))]
pub use on_path::{HiddenProgram, OnPath, SkippedFolder};
#[cfg(not(target_arch = "wasm32"))]
pub use places::closed;
#[cfg(not(target_arch = "wasm32"))]
pub use signed::{BySignature, ModuleKeys, Signature, module_text};
#[cfg(not(target_arch = "wasm32"))]
pub use start::{Launch, Process, Running, StartFailed, Wanted, not_started};
pub use sw_modules::{StartedBy, Stopping};
#[cfg(not(target_arch = "wasm32"))]
pub use withdrawals::{WithdrawnState, WithdrawnTexts};
#[cfg(not(target_arch = "wasm32"))]
pub use withdrawn::{Day, ListNumber, WITHDRAWN_BYTES_MAX, Withdrawal, WithdrawnList, withdraw};
pub use words::told;
#[cfg(not(target_arch = "wasm32"))]
pub use work::Work;

/// Whether `_file` lies where module programs do: never in a browser, which has none.
#[cfg(target_arch = "wasm32")]
pub const fn closed(_folders: &sw_paths::Folders, _file: &std::path::Path) -> bool {
    false
}

/// Which modules are in use or wait: another one says that they may be others now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Revision(u64);

/// The modules in use, and on a PC the programs they come from.
pub struct Programs {
    /// The app's own modules of steps and readers.
    #[cfg(not(target_arch = "wasm32"))]
    own: InUse,
    /// The app's own, then the allowed programs.
    in_use: Mutex<InUse>,
    /// How often the modules in use were replaced.
    revision: AtomicU64,
    /// The list a test put in its place.
    #[cfg(feature = "test-support")]
    instead: Mutex<Option<InUse>>,
    #[cfg(not(target_arch = "wasm32"))]
    kept: held::Kept,
}

impl Programs {
    /// The app's own modules alone.
    pub fn new() -> Arc<Self> {
        let own = InUse::own();
        Arc::new(Self {
            in_use: Mutex::new(own.clone()),
            revision: AtomicU64::new(0),
            #[cfg(not(target_arch = "wasm32"))]
            own,
            #[cfg(feature = "test-support")]
            instead: Mutex::default(),
            #[cfg(not(target_arch = "wasm32"))]
            kept: held::Kept::default(),
        })
    }

    /// The modules in use now: the app's own, then the programs the person allowed for them. Export modules are not among them.
    pub fn in_use(&self) -> InUse {
        #[cfg(feature = "test-support")]
        if let Some(instead) = locked(&self.instead).as_ref() {
            return instead.clone();
        }
        locked(&self.in_use).clone()
    }

    /// Which [modules in use](Self::in_use) these are, for one who keeps what they made of them: asked in every frame.
    pub fn revision(&self) -> Revision {
        Revision(self.revision.load(Ordering::Acquire))
    }

    /// Says that the modules in use are others now.
    #[cfg(any(feature = "test-support", not(target_arch = "wasm32")))]
    fn note_replaced(&self) {
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Puts `modules` in the place of those in use, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_instead(&self, modules: InUse) {
        *locked(&self.instead) = Some(modules);
        self.note_replaced();
    }
}
