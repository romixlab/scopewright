//! Any bytes a script's process sends are a message or an error, without a panic. Run it with
//! `cargo +nightly fuzz run script_message`; the seeds are in `corpus/script_message`, and `sw_link`'s tests replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_link/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
