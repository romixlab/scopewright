//! What is remembered of each device over restarts and projects (REC-22), with its file written on the pool for work
//! that blocks: a change counts at once, and no caller waits for the disk unless it asks how that went.

use crate::{Commands, marks};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_devices::{KeptInput, KeptInputs, KeptInputsError};
use sw_session_host::host::{self, Tasks};
use wire_weaver::call::Error;

/// The name of the work that writes the file.
const SAVE: &str = "sw-devices-kept";

/// Why a change is not kept over a restart.
#[derive(Debug)]
pub(crate) enum NotKept {
    /// The store refused it, or its file could not be written.
    Refused(KeptInputsError),
    /// The write did not start.
    NotStarted(Error),
}

impl core::fmt::Display for NotKept {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Refused(error) => error.fmt(f),
            Self::NotStarted(error) => error.fmt(f),
        }
    }
}

/// Reads and changes what is remembered of each device, by the device's key; a clone reaches the same.
#[derive(Clone)]
pub struct Keeper {
    kept: Arc<KeptInputs>,
    tasks: Arc<dyn Tasks>,
    /// A write waits to start, which takes along what changes until then.
    waits: Arc<AtomicBool>,
}

impl Keeper {
    pub(crate) fn new(tasks: Arc<dyn Tasks>) -> Self {
        Self { kept: Arc::default(), tasks, waits: Arc::default() }
    }

    /// What is remembered of the device `key`.
    pub fn of(&self, key: &str) -> KeptInput {
        self.kept.of(key)
    }

    /// Changes what is remembered of the device `key`, at once; the file follows by itself. `change` runs again on what
    /// the file holds then. What the file does not take is logged and written with the
    /// next change, or as the app quits.
    pub fn change(&self, key: &str, change: impl Fn(&mut KeptInput) + Send + 'static) {
        if let Err(error) = self.kept.change(key, change) {
            marks::device_not_kept(&error);
        }
        if self.waits.swap(true, Ordering::AcqRel) {
            return;
        }
        let (kept, waits) = (Arc::clone(&self.kept), Arc::clone(&self.waits));
        let save = move || {
            // before the changes are taken: one made from here on starts a write of its own
            waits.store(false, Ordering::Release);
            if let Err(error) = kept.save() {
                marks::device_not_kept(&error);
            }
        };
        if let Err(error) = self.tasks.blocking(SAVE, Box::new(save)) {
            self.waits.store(false, Ordering::Release);
            marks::device_not_kept(&error);
        }
    }

    /// Writes the changes the file does not hold yet, such as those of a write that failed; blocks on the disk. A failure
    /// is logged.
    pub(crate) fn write_rest(&self) {
        if let Err(error) = self.kept.save() {
            marks::device_not_kept(&error);
        }
    }

    /// As [Self::change], ready once the file holds it.
    pub(crate) async fn keep(&self, key: &str, change: impl Fn(&mut KeptInput) + Send + 'static) -> Result<(), NotKept> {
        self.kept.change(key, change).map_err(NotKept::Refused)?;
        let kept = Arc::clone(&self.kept);
        let saved = host::blocking(&*self.tasks, SAVE, move || kept.save()).await;
        saved.map_err(NotKept::NotStarted)?.map_err(NotKept::Refused)
    }
}

impl Commands {
    /// What the app remembers of each device, for the parts of the app that keep something there.
    pub fn keeper(&self) -> Keeper {
        self.process.keeper.clone()
    }

    /// What is remembered of every device, by its key.
    pub fn remembered(&self) -> std::collections::BTreeMap<String, KeptInput> {
        self.process.keeper.kept.all()
    }

    /// Keeps what is remembered of the devices in `file`, and names the devices as it says.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn remember_in(&self, file: std::path::PathBuf) {
        if let Err(error) = self.process.keeper.kept.keep_in(file) {
            marks::devices_not_read(&error);
        }
        let names = self.remembered().into_iter().filter_map(|(key, input)| Some((key, input.name?)));
        crate::hub::name(&self.process, names.collect());
    }
}
