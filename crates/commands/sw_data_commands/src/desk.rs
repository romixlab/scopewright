//! What the area keeps for the process: the tries that run, how files are read and opened, and the places of this PC.

use crate::running::Places;
use crate::tried::AllTries;
use std::sync::{Arc, Mutex};
use sw_data::import::Importer;
use sw_data::tables::Tables;
use sw_session_host::lock::locked;

/// Tells the bytes free on the drive of a folder.
#[cfg(not(target_arch = "wasm32"))]
pub type Drives = Arc<dyn Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync>;

/// Opens a file in the program the system has for it.
#[cfg(not(target_arch = "wasm32"))]
pub type Opener = Arc<dyn Fn(&std::path::Path) -> std::io::Result<()> + Send + Sync>;

/// What the area keeps for the process, whose sessions are `S`.
pub struct Desk<S> {
    /// The steps tried as jobs, with their answers (AI-41).
    pub tries: Arc<AllTries<S>>,
    /// Reads the files that are taken in, each in a process of its own (DATA-6).
    importer: Mutex<Importer>,
    /// Opens a file in the program the system has for it (DATA-2).
    #[cfg(not(target_arch = "wasm32"))]
    opener: Mutex<Opener>,
    /// Tells the bytes free on the drive of a folder that data is taken out to (DATA-2).
    #[cfg(not(target_arch = "wasm32"))]
    drives: Mutex<Drives>,
    /// The imports and previews that commands began and that still run.
    pub(crate) imports_running: Arc<Places>,
    /// What this PC keeps for every project and what is attached, once a call asked for it (DATA-8).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) places: Mutex<Option<Arc<sw_places::Places>>>,
}

impl<S> Desk<S> {
    /// One that opens files by `opener` and asks `drives` for the space left.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(opener: Opener, drives: Drives) -> Self {
        Self {
            tries: Arc::default(),
            importer: Mutex::new(Importer::beside_the_app()),
            opener: Mutex::new(opener),
            drives: Mutex::new(drives),
            imports_running: Arc::default(),
            places: Mutex::default(),
        }
    }

    /// One of a page, which has no files.
    #[cfg(target_arch = "wasm32")]
    pub fn new() -> Self {
        Self {
            tries: Arc::default(),
            importer: Mutex::new(Importer::beside_the_app()),
            imports_running: Arc::default(),
        }
    }

    /// What reads the files that are taken in.
    pub fn importer(&self) -> Importer {
        locked(&self.importer).clone()
    }

    /// What opens a file in another program.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn opener(&self) -> Opener {
        Arc::clone(&locked(&self.opener))
    }

    /// What tells the space left on a drive.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn drives(&self) -> Drives {
        Arc::clone(&locked(&self.drives))
    }

    /// Reads files by `importer` from now on.
    #[cfg(feature = "test-support")]
    pub fn use_importer(&self, importer: Importer) {
        *locked(&self.importer) = importer;
    }

    /// Opens files by `opener` from now on.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_opener(&self, opener: Opener) {
        *locked(&self.opener) = opener;
    }

    /// Asks `drives` for the space left from now on.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_drives(&self, drives: Drives) {
        *locked(&self.drives) = drives;
    }
}

/// The tables that callers fill in the project of a session.
#[derive(Default)]
pub struct Filled(pub(crate) Mutex<Option<Arc<Tables>>>);
