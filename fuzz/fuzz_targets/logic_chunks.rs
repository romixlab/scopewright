//! Any chunks of a logic analyzer read as levels, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_logic/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
