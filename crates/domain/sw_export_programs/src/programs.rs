//! The exports' side of the programs of this PC: the formats of those in use, and the start of one for an export.

use crate::ExportModules;
use core::time::Duration;
use eventfull_export_client::ExportProgram;
use eventfull_module_host::{Ended, Grants, ModuleFile, Relay};
use std::sync::{Arc, Mutex};
use sw_export::api::ExportModuleDyn;
use sw_export::{ExportError, Installed, Modules, Program, StartFailed, StartedBy, Starts, Stopping};
use sw_paths::Folders;
use sw_programs::{Candidate, ExportSide, Launch, Process, Running, Wanted, Work, told};
use sw_session_host::lock::locked;
use wire_weaver::call::BoxFuture;
use ww_si::Secs;

/// How long a program may take to answer a call of an export; the settings' own until the app gives them.
pub(super) type AnswerMax = Arc<Mutex<Option<Secs<u32>>>>;

/// Starts programs, for exports of any session.
struct ForExports {
    launch: Launch,
    answer_max: AnswerMax,
}

impl Starts for ForExports {
    fn start(&self, (file, known): (&ModuleFile, &Grants), by: StartedBy, stopping: Stopping) -> Result<Arc<dyn Program>, StartFailed> {
        let by = match by {
            StartedBy::Person => sw_programs::StartedBy::Person,
            StartedBy::Other => sw_programs::StartedBy::Other,
        };
        let answer_max = locked(&self.answer_max).unwrap_or(sw_settings::ExportsSettings::default().answer_max);
        let answer_max = Duration::from_secs(answer_max.get().into());
        let wanted = Wanted { file, known, work: Work::Export };
        let started = self.launch.start(wanted, (by, stopping), move |list, file, starter| {
            let started = ExportProgram::start(list, file, starter);
            async move { started.await.map(|program| program.with_answer_max(answer_max)) }
        });
        match started {
            Ok(program) => Ok(Arc::new(Started(program))),
            Err(sw_programs::StartFailed::Stopped) => Err(StartFailed::Stopped),
            Err(sw_programs::StartFailed::Failed(cause)) => Err(StartFailed::Failed(cause)),
        }
    }
}

/// A program that serves one export. Dropped, it is killed.
struct Started(Running<ExportProgram>);

impl Program for Started {
    fn module(&self) -> &dyn ExportModuleDyn {
        self.0.program()
    }

    fn stopped(&self) -> BoxFuture<'_, ()> {
        Box::pin(self.0.stopped())
    }

    fn said(&self) -> String {
        self.0.program().said()
    }
}

/// Why the program called `label` ended, where `error` is of a call to a program that did.
pub(super) fn ended(label: &str, error: &ExportError) -> Option<String> {
    let ExportError::Call(call) = error else { return None };
    let ended = call.cause()?.downcast_ref::<Ended>()?;
    Some(told(label, &ended.to_string(), &ended.said))
}

impl ExportModules {
    /// The modules in use with those of `found` in the place of the programs there were.
    fn with(&self, found: &[Candidate], launch: &Launch) -> Modules {
        let starts: Arc<dyn Starts> = Arc::new(ForExports { launch: launch.clone(), answer_max: Arc::clone(&self.answer_max) });
        let installed = |one: &Candidate| Installed { program: one.program.clone(), module: one.module.clone() };
        self.modules().with_programs(found.iter().map(installed).collect(), &starts)
    }

    /// Bounds each answer of a program of exports by `answer_max`, from the next start on.
    pub fn use_answer_max(&self, answer_max: Secs<u32>) {
        *locked(&self.answer_max) = Some(answer_max);
    }

    /// Reads what lies in the module folders and what the person allowed, for the programs of every contract, as
    /// [sw_programs::Programs::look]. Whether that changed what is listed.
    pub fn look(&self) -> bool {
        self.programs.look()
    }

    /// Uses the programs in `folders`, of every contract, as [sw_programs::Programs::use_programs].
    pub fn use_programs(&self, folders: &Folders, relay: Relay, process: Process) {
        self.programs.use_programs(folders, relay, process);
    }
}

impl ExportSide for ExportModules {
    fn refusals(&self, found: &[Candidate], launch: &Launch) -> Vec<Option<String>> {
        let modules = self.with(found, launch);
        (0..found.len()).map(|at| modules.refusal(at).map(str::to_owned)).collect()
    }

    fn take(&self, found: Vec<Candidate>, launch: &Launch) -> bool {
        let modules = self.with(&found, launch);
        let before = core::mem::replace(&mut *locked(&self.in_use), modules.clone());
        modules.list() != before.list()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_programs_know_the_id_of_the_apps_own_formats() {
        assert_eq!(sw_programs::APP, sw_export::BUILT_IN);
    }
}
