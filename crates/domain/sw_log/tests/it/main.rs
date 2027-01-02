//! Frames read with the table of a firmware file: those defmt is known to write, and those it never would.

mod captured;
mod corpus;
mod fuzzed;
mod hostile;
mod known;
#[cfg(not(target_arch = "wasm32"))]
mod search;
mod values;

use sw_log::firmware::Firmware;
use sw_log::fixture::elf;
use sw_log::lines::What;

/// A firmware whose raw frames are read with `entries`, the first at index 1.
fn firmware(entries: &[(&str, &str)]) -> Firmware {
    let elf = elf(&[], "raw", entries).expect("the file is written");
    Firmware::parse("app.elf", &elf).expect("the file is read")
}

/// The text of the one message `frame` holds.
fn text(entries: &[(&str, &str)], frame: &[u8]) -> String {
    match firmware(entries).read(frame).as_slice() {
        [(_, What::Message { text, .. })] => text.clone(),
        lines => panic!("no message: {lines:?}"),
    }
}

/// Why the one line of `frame` is bytes.
fn why(entries: &[(&str, &str)], frame: &[u8]) -> &'static str {
    match firmware(entries).read(frame).as_slice() {
        [(None, What::Bytes { why: Some(why), .. })] => why,
        lines => panic!("read after all: {lines:?}"),
    }
}
