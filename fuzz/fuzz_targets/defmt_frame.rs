//! Any bytes of a device's log become lines, without a panic and without a line that never ends.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_log/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
