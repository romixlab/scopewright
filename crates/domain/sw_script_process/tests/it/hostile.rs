//! Processes that do not obey: each ends its run with a fault, soon, and the app goes on.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use sw_script::{FakeHost, FakeSamples, Fault, FaultKind, Go, Host, Language, Limits, Samples, Value};
use sw_script_process::Processes;

use crate::serving::Echo;

fn processes(program: &str) -> Processes {
    let program: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/programs").join(program);
    Processes::new(Arc::new(Echo), Some(program))
}

/// How a program run by the process `program` ends.
fn run(program: &str) -> Fault {
    let host: Arc<dyn Host> = Arc::new(FakeHost::default());
    let before = Instant::now();
    let fault = processes(program).run("", &host, &Limits::default()).expect_err("no script ran");
    assert!(before.elapsed() < Duration::from_secs(10), "{:?}", before.elapsed());
    fault
}

#[test]
fn a_process_that_speaks_nonsense_is_ended() {
    for program in ["garbage.sh", "endless_frame.sh"] {
        let fault = run(program);
        assert_eq!(fault.kind, FaultKind::Died, "{fault}");
        assert!(fault.message.contains("nonsense"), "{fault}");
    }
}

#[test]
fn a_process_that_dies_says_why() {
    let fault = run("dies.sh");
    assert_eq!(fault.kind, FaultKind::Died);
    assert!(fault.message.contains("no room for it"), "{fault}");
}

#[test]
fn a_process_that_closes_its_output_and_goes_on_is_ended() {
    assert_eq!(run("closes.sh").kind, FaultKind::Died);
}

#[test]
fn a_process_that_is_not_there_is_a_fault_with_the_reason() {
    let fault = run("nothing.sh");
    assert_eq!(fault.kind, FaultKind::Died);
    assert!(fault.message.contains("nothing.sh") && fault.message.contains("did not start"), "{fault}");
    let host: Arc<dyn Host> = Arc::new(FakeHost::default());
    let fault = Processes::new(Arc::new(Echo), None).run("", &host, &Limits::default());
    assert!(fault.expect_err("nothing runs in the app instead").message.contains("where its own program is"));
}

#[test]
fn a_look_whose_process_speaks_nonsense_is_a_fault() {
    for program in ["garbage.sh", "endless_frame.sh", "dies.sh", "closes.sh"] {
        let made = processes(program).look("", &Limits::default(), Arc::new(|| Go::On));
        let fault = made.err().expect("it is no look");
        assert_eq!(fault.kind, FaultKind::Died, "{program}: {fault}");
    }
}

#[test]
fn a_process_that_ignores_a_stop_is_ended() {
    let host = FakeHost::default();
    host.stop_after(sw_script::Steps::new(0));
    let host: Arc<dyn Host> = Arc::new(host);
    let fault = processes("silent.sh").run("", &host, &Limits::default()).expect_err("it was stopped");
    assert!(fault.message.contains("did not stop") && fault.message.contains("on_end did not run"), "{fault}");

    let is_stopped = Arc::new(AtomicBool::new(false));
    let look = Arc::clone(&is_stopped);
    let go = Arc::new(move || if look.load(Ordering::Relaxed) { Go::End } else { Go::On });
    let input: Arc<dyn Samples> = Arc::new(FakeSamples::default());
    is_stopped.store(true, Ordering::Relaxed);
    let fault = processes("silent.sh")
        .analyse("", &input, &Value::Unit, &Limits::default(), go)
        .expect_err("it was stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "a stop stays a stop: {fault}");
}
