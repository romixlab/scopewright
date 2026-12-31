//! The program leaves nothing in the folder for passing files, however it ends.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How long the program may take to start an agent, or to end.
const WAIT_MAX: Duration = Duration::from_secs(60);

/// The program with the job `error-link`, `agent` as `model`, and `scratch` for its passing files.
fn started(scratch: &Path, logs: &Path, (agent, model): (&str, &str)) -> Child {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sw_agent_jobs"));
    command.args(["--only", "error-link", "--unread", "--agent", agent, "--model", model, "--logs"]);
    command.arg(logs).env("TMPDIR", scratch).stdin(Stdio::null()).stderr(Stdio::null());
    command.spawn().expect("the program starts")
}

/// The names in `scratch`.
fn held(scratch: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(scratch).expect("the scratch folder");
    entries.map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned()).collect()
}

/// Waits until `is_so`; the limit only ends a test that would wait for ever.
fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !is_so() {
        assert!(begun.elapsed() < WAIT_MAX, "{what} did not come");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(unix)]
fn a_stopped_run_leaves_nothing(signal: &str) {
    let (scratch, logs) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut program = started(scratch.path(), logs.path(), (env!("CARGO_BIN_EXE_scripted_agent"), "waits"));
    until("the agent", || {
        held(scratch.path()).iter().any(|name| scratch.path().join(name).join("waits").exists())
    });
    assert_eq!(held(scratch.path()).len(), 2, "the bench's folder and the job's");
    let sent = Command::new("kill").args([signal, &program.id().to_string()]).status().expect("kill runs");
    assert!(sent.success());
    until("the end", || program.try_wait().expect("its state").is_some());
    assert_eq!(program.wait().expect("its end").code(), Some(1), "it ended by itself, not by the signal");
    assert_eq!(held(scratch.path()), Vec::<String>::new());
}

#[cfg(unix)]
#[test]
fn a_run_stopped_with_ctrl_c_leaves_nothing() {
    a_stopped_run_leaves_nothing("-INT");
}

#[cfg(unix)]
#[test]
fn a_terminated_run_leaves_nothing() {
    a_stopped_run_leaves_nothing("-TERM");
}

#[test]
fn a_failed_run_leaves_nothing() {
    let (scratch, logs) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut program = started(scratch.path(), logs.path(), ("/no/such/agent", "none"));
    assert_eq!(program.wait().expect("its end").code(), Some(1));
    assert_eq!(held(scratch.path()), Vec::<String>::new());
}

#[test]
fn a_finished_run_leaves_nothing() {
    let (scratch, logs) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("a folder"));
    let mut program = started(scratch.path(), logs.path(), (env!("CARGO_BIN_EXE_scripted_agent"), "none"));
    assert_eq!(program.wait().expect("its end").code(), Some(0));
    assert_eq!(held(scratch.path()), Vec::<String>::new());
}
