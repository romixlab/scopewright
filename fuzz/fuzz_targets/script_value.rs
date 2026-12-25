//! Any value a script's process sends is one the app takes or an error, without a panic. Run it with
//! `cargo +nightly fuzz run script_value`; the seeds are in `corpus/script_value`, and `sw_script_process`' tests replay
//! them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_script_process/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
