//! A program started, limited, confined and ended, each way it can end.

use core::future::poll_fn;
use core::task::{Context, Waker};
use std::io::Read as _;
use std::path::Path;
use sw_process::{Death, Program, start};
#[cfg(target_os = "linux")]
use sw_process::{OpenPart, stays_open};
#[cfg(unix)]
use sw_process::{Running, on_runtime};
use ww_si::{Bytes, Millis};

const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_process_child");
/// Where the host holds the limit: the program's own room and its start.
const MEMORY: Bytes<u64> = Bytes::new(128 << 20);

/// What the program writes when told `what`, and why it ends.
fn run(what: &str) -> (String, Death) {
    run_at(&[what])
}

/// [run] with more than one argument.
fn run_at(args: &[&str]) -> (String, Death) {
    let (running, input, mut output) = start(Path::new(PROGRAM), args, MEMORY).expect("it starts");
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
#[cfg(any(target_os = "linux", windows))]
fn the_program_sees_no_file_no_network_and_no_environment() {
    let file = tempfile::NamedTempFile::new().expect("a file of the person");
    let path = file.path().to_str().expect("a path that is text");
    let held = if cfg!(windows) { "Host" } else { "Itself" };
    let said = run_at(&["look", path]).0;
    let network = said.strip_prefix(&format!("{held} false Some(")).and_then(|rest| rest.strip_suffix(") 0"));
    // nobody listens there, which a program outside its walls is told; Windows has an error of its own or none in time
    assert!(network.is_some_and(|error| error != "ConnectionRefused"), "{said}");
    if cfg!(target_os = "linux") {
        assert_eq!(network, Some("PermissionDenied"));
    }
}

#[test]
#[cfg(target_os = "linux")]
fn the_program_reaches_no_other_program() {
    let folder = tempfile::tempdir().expect("a folder");
    let socket = folder.path().join("socket");
    let _listens = std::os::unix::net::UnixListener::bind(&socket).expect("a socket of this test");
    let at = socket.to_str().expect("a plain path");
    let (running, _input, mut output) = start(Path::new(PROGRAM), &["reach", at], MEMORY).expect("it starts");
    let mut said = String::new();
    output.read_to_string(&mut said).expect("it writes text");
    assert_eq!(running.gone().death, Death::Done);
    let mut open: Vec<_> = said.lines().filter(|line| !line.ends_with("Some(PermissionDenied)")).collect();
    // an older kernel closes no signals, and says so
    open.retain(|line| !line.starts_with("signal") || !stays_open().contains(&OpenPart::Programs));
    assert!(said.lines().count() == 5 && open.is_empty(), "{said}");
}

/// A shell of the system, which confines nothing: it stands for a program that could start others.
#[cfg(unix)]
fn shell(text: &str) -> (Running, sw_process::Input, sw_process::Output) {
    start(Path::new("/bin/sh"), &["-c", text], MEMORY).expect("it starts")
}

#[test]
#[cfg(unix)]
fn what_the_program_started_ends_with_it() {
    // the second one waits for a word of the test, with all of the first one's pipes
    let (running, mut input, mut output) = shell("exec 3<&0; (read word <&3; echo lived) & exit 0");
    assert_eq!(running.gone().death, Death::Done);
    // nobody may be there to read it
    std::io::Write::write_all(&mut input, b"go\n").ok();
    let mut said = String::new();
    output.read_to_string(&mut said).expect("it reads");
    assert_eq!(said, "", "it was ended");
}

#[test]
#[cfg(target_os = "linux")]
fn a_program_that_leaves_the_group_holds_nobody_up() {
    let (running, mut input, mut output) = shell("exec 3<&0; setsid sh -c 'echo left; read word; echo $word' <&3 & wait");
    let mut left = [0; 5];
    output.read_exact(&mut left).expect("it left the group");
    assert!(matches!(running.end().death, Death::Killed(_)), "the shell waited for it");
    std::io::Write::write_all(&mut input, b"go\n").expect("it still reads");
    let mut said = String::new();
    output.read_to_string(&mut said).expect("it reads");
    assert_eq!(said, "go\n", "it held the pipes all the time");
}

#[test]
#[cfg(target_os = "linux")]
fn a_program_outlives_the_thread_that_asked_for_it() {
    let asks = std::thread::spawn(|| start(Path::new(PROGRAM), &["wait"], MEMORY).expect("it starts"));
    let (running, input, _output) = asks.join().expect("no panic");
    drop(input);
    assert_eq!(running.gone().death, Death::Done, "it ended by itself");
}

#[test]
#[cfg(unix)]
fn a_program_nobody_started_does_not_go_on() {
    let alone = std::process::Command::new(PROGRAM).arg("wait").stderr(std::process::Stdio::null()).status();
    assert!(!alone.expect("it starts").success(), "it does not know its host");
}

/// A file of this test that would pass to every program it starts, and its number.
#[cfg(unix)]
fn left_open() -> (std::fs::File, i32) {
    use std::os::fd::AsRawFd as _;
    let file = tempfile::tempfile().expect("a file");
    rustix::io::fcntl_setfd(&file, rustix::io::FdFlags::empty()).expect("it takes the mark off");
    let number = file.as_raw_fd();
    (file, number)
}

#[test]
#[cfg(unix)]
fn what_the_host_has_open_does_not_pass_to_the_program() {
    let (_file, number) = left_open();
    let look = format!("if [ -e /dev/fd/{number} ]; then echo open; else echo closed; fi");
    let plain = std::process::Command::new("/bin/sh").args(["-c", &look]).output().expect("it runs");
    assert_eq!(plain.stdout, b"open\n", "any other start passes it on");
    let (running, _input, mut output) = shell(&look);
    let mut said = String::new();
    output.read_to_string(&mut said).expect("it reads");
    assert_eq!(said, "closed\n");
    assert_eq!(running.gone().death, Death::Done);
}

#[test]
#[cfg(target_os = "linux")]
fn a_program_that_got_a_file_of_its_host_does_not_go_on() {
    let (_file, number) = left_open();
    // who started the test may have left files open, of which the program would name the first
    close_fds::set_fds_cloexec(3, &[number]);
    let host = std::process::id().to_string();
    let run = std::process::Command::new(PROGRAM).args(["", &host]).output().expect("it starts");
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(!run.status.success(), "it goes on");
    assert!(said.contains(&format!("it was started with the open file {number}")), "{said}");
}

#[test]
fn a_program_that_is_not_there_does_not_start() {
    let missing = Path::new(PROGRAM).with_file_name("no_such_program");
    assert!(start(&missing, &[], MEMORY).is_err());
}

/// A program that waits for its input to close, and that input.
fn waiting() -> (Program, sw_process::Input, sw_process::Output) {
    let (running, input, output) = start(Path::new(PROGRAM), &["wait"], MEMORY).expect("it starts");
    (Program::new(running).expect("a thread that waits"), input, output)
}

/// Why `program` is gone, asked as a link asks: without waiting, until it is woken.
fn told(program: &Program) -> Death {
    futures_lite::future::block_on(poll_fn(|cx| program.poll_end(cx))).death
}

#[test]
fn a_program_that_ends_wakes_whoever_asked() {
    let (program, input, _output) = waiting();
    let mut cx = Context::from_waker(Waker::noop());
    assert!(program.poll_end(&mut cx).is_pending(), "it waits for its input");
    let mut input = Some(input);
    let death = futures_lite::future::block_on(poll_fn(|cx| {
        let end = program.poll_end(cx);
        // it ends only after somebody asked, so that this must be woken
        drop(input.take());
        end
    }));
    assert_eq!(death.death, Death::Done);
    assert_eq!(told(&program), Death::Done, "it is told once only");
}

#[test]
fn a_kill_twice_and_after_the_end_is_the_same_as_one() {
    let (program, _input, _output) = waiting();
    program.kill();
    program.kill();
    let death = told(&program);
    assert!(!matches!(death, Death::Done), "it still waited: {death:?}");
    program.kill();
    assert_eq!(told(&program), death);
    // one that ended by itself keeps its own reason
    let (program, input, _output) = waiting();
    drop(input);
    assert_eq!(told(&program), Death::Done);
    program.kill();
    assert_eq!(told(&program), Death::Done);
}

#[test]
fn the_last_one_that_lets_go_ends_the_program() {
    let (program, _input, mut output) = waiting();
    let other = program.clone();
    drop(program);
    assert!(other.wait_end(Millis::new(0)).is_none(), "somebody still has it");
    drop(other);
    let mut said = Vec::new();
    // its output closes with it, and the input is still open
    output.read_to_end(&mut said).expect("it reads");
    assert!(said.is_empty(), "{said:?}");
}

#[test]
#[cfg(unix)]
fn a_kill_takes_what_the_program_started() {
    let (running, mut input, mut output) = shell("exec 3<&0; (echo there; read word <&3; echo lived) & read word");
    let program = Program::new(running).expect("a thread that waits");
    let mut there = [0; 6];
    output.read_exact(&mut there).expect("the second one runs");
    program.kill();
    assert!(matches!(told(&program), Death::Killed(_)), "the shell waited for a word");
    // nobody may be there to read it
    std::io::Write::write_all(&mut input, b"go\n").ok();
    let mut said = String::new();
    output.read_to_string(&mut said).expect("it reads");
    assert_eq!(said, "", "it was ended");
}

#[test]
#[cfg(unix)]
fn the_pipes_of_a_program_work_on_a_runtime() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let (running, input, output) = shell("read word; echo \"$word back\"");
    let program = Program::new(running).expect("a thread that waits");
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().build().expect("a runtime");
    let said = runtime.block_on(async {
        let (mut input, mut output) = on_runtime(input, output).expect("they are pipes");
        input.write_all(b"there\n").await.expect("it reads");
        let mut said = String::new();
        output.read_to_string(&mut said).await.expect("it writes text");
        said
    });
    assert_eq!(said, "there back\n");
    assert_eq!(told(&program), Death::Done);
}
