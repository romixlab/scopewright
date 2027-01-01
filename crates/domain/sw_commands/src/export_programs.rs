//! The modules in use as the app uses them, and the programs of this PC they come from (FILE-15, DATA-14). None of it is a
//! command.

use crate::commands::Commands;
use crate::process::Process;
#[cfg(not(target_arch = "wasm32"))]
use eventfull_module_host::Relay;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use sw_data_api::ImporterEntryOwned;
use sw_export_programs::Revision;
#[cfg(not(target_arch = "wasm32"))]
use sw_export_programs::{ExportModules, ModuleKeys, Programs};
use sw_modules::InUse;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::ChangeKind;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_host::lock::locked;

impl Process {
    /// The modules of steps and readers in use now: the app's own, then the programs the person allowed.
    pub(crate) fn modules_in_use(&self) -> InUse {
        self.export_modules.programs().in_use()
    }
}

impl Commands {
    /// The modules of steps and readers in use now: the app's own, then the programs the person allowed, each marked where
    /// it has the network.
    pub fn modules_in_use(&self) -> InUse {
        self.process.modules_in_use()
    }

    /// Which modules those are now, for one who keeps what they made of them: it is asked in every frame.
    pub fn modules_revision(&self) -> Revision {
        self.process.export_modules.programs().revision()
    }

    /// Every importer there is, with what a module that waits calls its own: for the menus of the app's own window (FILE-26).
    pub fn importers(&self) -> Vec<ImporterEntryOwned> {
        sw_data_commands::all_importers(&self.modules_in_use())
    }

    /// Every entry that a module in use puts into the app's menus, as `data.module_entries` lists them (DATA-25).
    pub fn module_entries(&self) -> Vec<sw_module_entries::Entry> {
        sw_module_entries::entries(&self.modules_in_use(), &self.process.export_modules.modules())
    }

    /// The decoders and analyses of the programs the person allowed, for the menus of the lanes (DEC-7).
    pub fn track_programs(&self) -> Vec<sw_jobs::program::ProgramSource> {
        sw_pipelines::sources(self.modules_in_use())
    }

    /// Puts `modules` in the place of those in use, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_modules(&self, modules: InUse) {
        self.process.export_modules.programs().use_instead(modules);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Commands {
    /// Takes `keys` as those whose signatures allow a module program (DATA-23). Called once, by the app, before
    /// [Self::use_export_programs]; without it none does.
    pub fn trust_module_keys(&self, keys: ModuleKeys) {
        self.process.export_modules.programs().trust(keys);
    }

    /// Looks for module programs in the folders of `path`, a value of PATH, too (DATA-24). Called once, by the app, before
    /// [Self::use_export_programs]; without it no folder of PATH is read.
    pub fn search_programs_on_path(&self, path: std::ffi::OsString) {
        self.process.export_modules.programs().search_path(path);
    }

    /// Uses the module programs of this PC, of every contract, each started through `relay`. Called once, at the app's
    /// start; nothing where the process has no folders.
    pub fn use_export_programs(&self, relay: Relay) {
        let Some(folders) = locked(&self.process.folders).clone() else {
            return;
        };
        let process = Arc::downgrade(&self.process);
        let changed = move || {
            if let Some(process) = process.upgrade() {
                process.note(ChangeKind::Sessions);
            }
        };
        let process = sw_export_programs::Process {
            tasks: Arc::clone(&self.process.tasks),
            clock: Arc::clone(&self.process.clock),
            changed: Arc::new(changed),
        };
        self.process.export_modules.use_programs(&folders, relay, process);
    }

    /// The modules that write files.
    pub fn export_modules(&self) -> &Arc<ExportModules> {
        &self.process.export_modules
    }

    /// The module programs of this PC, for the app's window: it alone allows one.
    pub fn module_programs(&self) -> &Arc<Programs> {
        self.process.export_modules.programs()
    }
}
