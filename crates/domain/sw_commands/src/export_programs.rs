//! The export programs of this PC as the app uses them (FILE-15). Neither is a command.

use crate::Commands;
use crate::export_modules::{ExportModules, Process};
use eventfull_module_host::Relay;
use std::sync::Arc;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;

impl Commands {
    /// Uses the export programs of this PC, each started through `relay`. Called once, at the app's start; nothing where
    /// the process has no folders.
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
        let process = Process {
            tasks: Arc::clone(&self.process.tasks),
            clock: Arc::clone(&self.process.clock),
            changed: Arc::new(changed),
        };
        self.process.export_modules.use_programs(&folders, relay, process);
    }

    /// The export modules, for the app's window: it alone allows a program.
    pub fn export_modules(&self) -> &Arc<ExportModules> {
        &self.process.export_modules
    }
}
