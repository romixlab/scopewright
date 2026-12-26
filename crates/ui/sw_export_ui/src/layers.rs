//! The layers of settings under those of an export: what a project, the program and the modules say.

use sw_api::sw_session_api::ExportDefaultsOwned;
use sw_module_form::Groups;

/// The layers under those of an export.
pub(crate) struct Below {
    /// Every field of every group of the modules here.
    pub(crate) module: Groups,
    /// What the program's settings change.
    pub(crate) program: Groups,
    /// What the project changes; it can name groups of modules that are not here.
    pub(crate) project: Groups,
}

impl Below {
    /// The layers a command answered.
    pub(crate) fn read(given: &ExportDefaultsOwned) -> Result<Self, serde_json::Error> {
        let read = |text: &str| {
            if text.is_empty() {
                Ok(Groups::new())
            } else {
                serde_json::from_str(text)
            }
        };
        Ok(Self {
            module: read(&given.module)?,
            program: read(&given.program)?,
            project: read(&given.project)?,
        })
    }
}
