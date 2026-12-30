//! Any file is known as a CAN log or not, and its lines are read, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_can/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
