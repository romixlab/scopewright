//! The export modules in use (FILE-15): the app's own formats, and those of the programs the person allowed.
//!
//! [sw_programs] owns the programs of every contract: the folders, the list of what the person allowed, the looks and the
//! starts. This is the exports' side over it: what the formats of those programs are, one started for an export, and what
//! a person reads where one fails. [ExportsLevel] serves `session.exports` with them, over the [ExportHost] that runs it.

use std::sync::{Arc, Mutex};
use sw_api_types::Effects;
use sw_export::{Chosen, ExportError, Modules, Program, StartFailed};
use sw_programs::told;
use sw_session_host::lock::locked;

mod exports;
mod host;
#[cfg(not(target_arch = "wasm32"))]
mod programs;

pub use exports::{ExportsLevel, instructions};
pub use host::{Export, ExportHost, ExportedSession};
#[cfg(not(target_arch = "wasm32"))]
pub use sw_programs::{
    BySignature, HiddenProgram, ModuleKeys, OnPath, Place, Process, ProgramList, ProgramRow, Signature, SkippedFolder, Withdrawn,
    WithdrawnState, WithdrawnTexts, Work, WorkRow, module_text, withdraw,
};
pub use sw_programs::{Programs, Revision, StartedBy, Stopping, closed};

/// Whether `file` is only for the person: among the projects without a name, or of the export programs.
///
/// # Errors
///
/// When the system does not resolve it.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_the_persons(folders: &sw_paths::Folders, file: &std::path::Path) -> Result<bool, sw_actors::PathRefused> {
    Ok(sw_actors::lies_in(&folders.untitled(), file)? || closed(folders, file))
}

/// The export modules in use, and on a PC the programs they come from.
pub struct ExportModules {
    /// The app's own and the allowed programs.
    in_use: Mutex<Modules>,
    /// The programs of every contract, and the modules in use of the others.
    programs: Arc<Programs>,
    #[cfg(not(target_arch = "wasm32"))]
    answer_max: programs::AnswerMax,
}

impl ExportModules {
    /// The app's own module alone.
    pub fn new() -> Arc<Self> {
        let modules = Arc::new(Self {
            in_use: Mutex::new(Modules::built_in().expect("the app's own export module reads, as sw_export's tests hold")),
            programs: Programs::new(),
            #[cfg(not(target_arch = "wasm32"))]
            answer_max: programs::AnswerMax::default(),
        });
        #[cfg(not(target_arch = "wasm32"))]
        {
            let side: std::sync::Weak<Self> = Arc::downgrade(&modules);
            modules.programs.serve_exports(side);
        }
        modules
    }

    /// The programs of every contract, and the modules of steps and readers in use.
    pub const fn programs(&self) -> &Arc<Programs> {
        &self.programs
    }

    /// The modules in use now.
    pub fn modules(&self) -> Modules {
        locked(&self.in_use).clone()
    }

    /// The effects a call is judged by: those it `declared`, and outbound where it tells an export program that can open
    /// connections of the data. The call is its path, its arguments as text, and how much of them that text leaves out.
    pub fn judged<'a>(&self, declared: Effects, path: &str, args: impl FnOnce() -> Option<&'a str>) -> Effects {
        if self.sends(path, args) {
            declared.union(Effects::OUTBOUND)
        } else {
            declared
        }
    }

    /// Whether the call at `path` with `args` starts a program that can open connections; whether it may where `args`
    /// gives none: arguments not known whole may name any format. They are read for the calls of [TELLING] alone.
    fn sends<'a>(&self, path: &str, args: impl FnOnce() -> Option<&'a str>) -> bool {
        if !TELLING.contains(&path) {
            return false;
        }
        self.modules().has_network(args().and_then(format_named).as_deref())
    }
}

/// Whether the command at `path` starts the program of the format it names.
#[must_use]
pub fn starts_programs(path: &str) -> bool {
    TELLING.contains(&path)
}

/// The format that the arguments `args` of a call name, as text.
#[must_use]
pub fn format_named(args: &str) -> Option<String> {
    let args = serde_json::from_str::<serde_json::Value>(args).ok()?;
    args.get("format")?.as_str().map(str::to_owned)
}

/// The commands that start the program of the format they name.
const TELLING: [&str; 3] = ["session.exports.preview", EXPORTING, "session.exports.targets"];

/// The command that writes an export.
pub const EXPORTING: &str = "session.exports.start";

/// Who a failure of an export is told of: the program of its format, where it has one.
pub struct Blame {
    label: Option<String>,
    program: Option<Arc<dyn Program>>,
}

impl Blame {
    /// Of `format`, as it is now: started or not.
    pub fn of(format: &Chosen) -> Self {
        Self {
            label: format.program().map(str::to_owned),
            program: format.started(),
        }
    }

    /// Why the program did not start, as a person reads it.
    pub fn not_started(&self, error: &StartFailed) -> String {
        let label = self.label.as_deref().unwrap_or_default();
        #[cfg(not(target_arch = "wasm32"))]
        if let StartFailed::Failed(cause) = error {
            return sw_programs::not_started(label, &**cause);
        }
        format!("{label}: {error}")
    }

    /// What a person reads of `error` where a program of its own caused it; `None` for any other failure.
    pub fn words(&self, error: &ExportError) -> Option<String> {
        let label = self.label.as_deref()?;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(text) = programs::ended(label, error) {
            return Some(text);
        }
        let said = self.program.as_ref().map(|program| program.said()).unwrap_or_default();
        match error {
            ExportError::Module(_) | ExportError::Call(_) | ExportError::Answer(_) => Some(told(label, &error.to_string(), &said)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_call_that_starts_a_program_with_the_network_sends() {
        let modules = super::ExportModules::new();
        let own = r#"{"format":"tech.vhrd.scopewright/csv"}"#;
        assert!(!modules.sends("session.exports.preview", || Some(own)), "the app's own format");
        assert!(!modules.sends("session.exports.preview", || None), "no program is there");
    }
}
