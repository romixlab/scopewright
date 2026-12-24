//! The app's side: a language whose scripts each run in a process of their own.

use crate::{analysis, decoder, program};
use core::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_decode_api::DecoderKind;
use sw_script::{Checked, Fault, Go, Host, Language, Limits, MadeTrack, Samples, Table, Value};
use sw_script_api::ScriptUse;

/// A [Language] that only checks texts in the app. All else runs in a process, one for each run, analysis and decoder;
/// where that does not start, the run fails and nothing runs in the app instead.
pub struct Processes {
    language: Arc<dyn Language>,
    program: Option<PathBuf>,
}

impl fmt::Debug for Processes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Processes").field("program", &self.program).finish_non_exhaustive()
    }
}

impl Processes {
    /// Checks with `language` and runs the worker's program at `program`; `None` when the app does not know where that
    /// is, which each run then says. A bare name would be looked up on the system's path, so give a whole path.
    #[must_use]
    pub fn new(language: Arc<dyn Language>, program: Option<PathBuf>) -> Self {
        Self { language, program }
    }

    /// As [Self::new], with the worker beside the app's own program.
    #[must_use]
    pub fn beside_the_app(language: Arc<dyn Language>) -> Self {
        let program = std::env::current_exe().ok().map(|app| app.with_file_name(sw_link::WORKER_FILE));
        Self::new(language, program)
    }

    fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }
}

impl Language for Processes {
    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.language.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        program::run(self.program(), text, host, limits)
    }

    fn analyse(
        &self,
        text: &str,
        input: &Arc<dyn Samples>,
        settings: &Value,
        limits: &Limits,
        go: Arc<dyn Fn() -> Go + Send + Sync>,
    ) -> Result<Vec<MadeTrack>, Fault> {
        analysis::analyse(self.program(), text, (&**input, settings), limits, &go)
    }

    fn settings(&self, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Value, Fault> {
        analysis::settings(self.program(), text, limits, &go)
    }

    fn decoder(&self, name: &str, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<DecoderKind, Fault> {
        decoder::kind(self.program.clone(), name, text, limits, go)
    }
}
