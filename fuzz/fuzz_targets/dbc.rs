//! Any file is read as far as it goes, and its signals are read out of any frame, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_dbc/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
