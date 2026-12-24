//! A program started, limited, confined and ended, each way it can end.

use std::io::Read as _;
use std::path::Path;
use sw_process::{Death, start};
use ww_si::Bytes;

const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_process_child");
/// Where the host holds the limit: the program's own room and its start.
const MEMORY: Bytes<u64> = Bytes::new(128 << 20);

/// What the program writes when told `what`, and why it ends.
fn run(what: &str) -> (String, Death) {
    let (running, input, mut output) = start(Path::new(PROGRAM), &[what], MEMORY).expect("it starts");
    let mut written = String::new();
    output.read_to_string(&mut written).expect("it writes text");
    drop(input);
    (written, running.gone().death)
}

#[test]
#[cfg(any(target_os = "linux", windows))]
fn memory_past_the_limit_ends_the_program() {
    let (written, death) = run("fill");
    assert_eq!(death, Death::Memory);
    let filled = written.lines().last().and_then(|last| last.parse::<u32>().ok()).expect("it took some");
    assert!((32..=128).contains(&filled), "{filled} MiB of 64");
}

#[test]
fn a_stack_that_overflows_ends_the_program_alone() {
    assert_eq!(run("deep").1, Death::Stack);
}

#[test]
fn a_panic_and_a_failure_say_what_happened() {
    assert_eq!(run("panic").1, Death::Panic("on purpose".to_owned()));
    assert_eq!(run("fail").1, Death::Failed("no such thing".to_owned()));
    assert_eq!(run("flood").1, Death::Done);
}

#[test]
fn the_program_ends_when_its_host_lets_go() {
    let (running, input, _output) = start(Path::new(PROGRAM), &["wait"], MEMORY).expect("it starts");
    drop(input);
    assert_eq!(running.gone().death, Death::Done);
    let (running, _input, _output) = start(Path::new(PROGRAM), &["wait"], MEMORY).expect("it starts");
    assert!(!matches!(running.end().death, Death::Done), "it still waited");
}

#[test]
#[cfg(target_os = "linux")]
fn the_program_sees_no_file_no_network_and_no_environment() {
    assert_eq!(run("look").0, "Itself false Some(PermissionDenied) 0");
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = Path::new(PROGRAM).with_file_name("no_such_program");
    assert!(start(&missing, &[], MEMORY).is_err());
}
