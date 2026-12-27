//! Any snapshot of a board and any names for it are a picture or an error, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_pcb/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
