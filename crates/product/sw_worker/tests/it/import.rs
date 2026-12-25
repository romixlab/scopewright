//! The reader of an import.

use crate::PROGRAM;
use std::process::{Command, Stdio};

/// It says why it reads nothing, instead of serving decoders to an app that sends a text.
#[test]
fn the_import_program_is_no_decoder() {
    let ran = Command::new(PROGRAM)
        .args([sw_data::import::IMPORT_ARG, &std::process::id().to_string()])
        .stdin(Stdio::null())
        .output()
        .expect("the program starts");
    assert!(!ran.status.success());
    let told = String::from_utf8_lossy(&ran.stderr);
    assert!(told.contains("reads no imports"), "{told}");
}
