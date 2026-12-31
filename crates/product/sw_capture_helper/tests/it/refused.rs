//! What the program refuses before it opens anything.

use crate::helper::command;
use std::process::Stdio;
use sw_os_traffic::Refused;

/// Why there was no capture with `args`, and what was said.
fn refused(args: &str) -> (Option<Refused>, String) {
    let output = command(args)
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .stdout(Stdio::piped())
        .output()
        .expect("started");
    assert_eq!(output.stdout, b"", "{args}: nothing is written");
    let code = output.status.code().expect("it ends by itself");
    (Refused::of_code(code), String::from_utf8(output.stderr).expect("text"))
}

#[test]
fn arguments_outside_the_list_are_refused() {
    let line = |what| format!("scopewright-capture: {what}\n");
    assert_eq!(refused(""), (Some(Refused::Arguments), line("no source is named")));
    assert_eq!(refused("--card lo --write x"), (Some(Refused::Arguments), line("an argument is not known")));
    assert_eq!(refused("--card a/b"), (Some(Refused::Arguments), line("the value of --card is not allowed")));
}

#[test]
fn a_card_that_is_not_there_is_no_source() {
    let (why, said) = refused("--card not_a_card");
    assert_eq!(
        (why, said.as_str()),
        (Some(Refused::NoSource), "scopewright-capture: not_a_card: there is no such card\n")
    );
}

#[test]
fn a_bus_that_is_not_there_is_no_source() {
    let (why, said) = refused("--usb 65535");
    assert_eq!(why, Some(Refused::NoSource), "{said}");
}

#[test]
fn an_output_that_is_no_pipe_is_refused() {
    let file = tempfile::NamedTempFile::new().expect("a file");
    let output = command("--card lo")
        .stdin(Stdio::null())
        .stdout(file.reopen().expect("open"))
        .output()
        .expect("started");
    assert_eq!(output.status.code(), Some(Refused::Arguments.code().into()));
    assert_eq!(file.as_file().metadata().expect("told").len(), 0, "nothing is written");
}
