//! The app's side: a language whose scripts each run in a process of their own.

use crate::{analysis, decoder, look, program};
use core::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use sw_decode_api::DecoderKind;
use sw_filter::{Filter, FilterError, Names};
use sw_process::OpenPart;
use sw_script::{Checked, Fault, Go, Host, Language, Limits, Look, MadeTrack, Samples, Table, Value};
use sw_script_api::ScriptUse;

/// A [Language] that only checks texts in the app. All else runs in a process, one for each run, analysis, decoder and look;
/// where that does not start, the run fails and nothing runs in the app instead.
pub struct Processes {
    language: Arc<dyn Language>,
    program: Option<PathBuf>,
    /// What this system leaves open to a script, for the person.
    open: Option<String>,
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
        Self { language, program, open: said(&sw_process::stays_open()) }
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

/// `open` as a sentence; `None` when nothing is.
fn said(open: &[OpenPart]) -> Option<String> {
    let parts: Vec<_> = open.iter().map(ToString::to_string).collect();
    let (last, first) = parts.split_last()?;
    let parts = if first.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", first.join(", "))
    };
    Some(format!(
        "On this system only the script language keeps a script from {parts}: the system does not close them to its process."
    ))
}

impl Language for Processes {
    fn stays_open(&self) -> Option<String> {
        self.open.clone()
    }

    fn check(&self, text: &str, used_as: ScriptUse, table: &Table) -> Checked {
        self.language.check(text, used_as, table)
    }

    fn run(&self, text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
        program::run((self.program(), self.open.as_deref()), text, host, limits)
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

    // it is read here and never run
    fn filter(&self, text: &str, names: &dyn Names) -> Result<Filter, FilterError> {
        self.language.filter(text, names)
    }

    fn look(&self, text: &str, limits: &Limits, go: Arc<dyn Fn() -> Go + Send + Sync>) -> Result<Box<dyn Look>, Fault> {
        look::look(self.program(), text, limits, go)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_script::FakeHost;

    /// No text is ever run or checked in these tests.
    struct Nothing;

    impl Language for Nothing {
        fn check(&self, _text: &str, _used_as: ScriptUse, _table: &Table) -> Checked {
            Checked::default()
        }

        fn run(&self, _text: &str, _host: &Arc<dyn Host>, _limits: &Limits) -> Result<(), Fault> {
            unreachable!("it runs in a process")
        }

        fn analyse(
            &self,
            _text: &str,
            _input: &Arc<dyn Samples>,
            _settings: &Value,
            _limits: &Limits,
            _go: Arc<dyn Fn() -> Go + Send + Sync>,
        ) -> Result<Vec<MadeTrack>, Fault> {
            unreachable!("it runs in a process")
        }

        fn decoder(
            &self,
            _name: &str,
            _text: &str,
            _limits: &Limits,
            _go: Arc<dyn Fn() -> Go + Send + Sync>,
        ) -> Result<DecoderKind, Fault> {
            unreachable!("it runs in a process")
        }
    }

    /// What a run in a process of `program`, which runs no script, prints on a system that leaves `open` open.
    fn printed(open: &[OpenPart], program: Option<PathBuf>) -> Vec<String> {
        let processes = Processes { open: said(open), ..Processes::new(Arc::new(Nothing), program) };
        assert_eq!(processes.stays_open(), said(open));
        let fake = Arc::new(FakeHost::default());
        let host: Arc<dyn Host> = fake.clone();
        processes.run("", &host, &Limits::default()).expect_err("no script runs there");
        fake.lines()
    }

    /// P2482#24dec-1041c
    #[test]
    fn a_run_says_first_what_the_system_leaves_open() {
        // a program that is there on every system: this one. Started with SCRIPT_ARG it runs the tests with `script` in their
        // names, which this one must not have, and says nothing a script's process says
        let starts = std::env::current_exe().expect("this test's program");
        let open = [OpenPart::Files, OpenPart::Network, OpenPart::Programs];
        let lines = printed(&open, Some(starts.clone()));
        let [line] = &*lines else { panic!("one line: {lines:?}") };
        assert!(line.contains("from files, the network and other programs:"), "{line}");
        assert_eq!(printed(&[], Some(starts)), Vec::<String>::new(), "nothing to say where all is closed");
        // the line comes after the start: printed by a run that stands ready it waits, and the process is there meanwhile
        assert_eq!(printed(&open, None), Vec::<String>::new(), "nothing ran that could reach what is open");
    }
}
