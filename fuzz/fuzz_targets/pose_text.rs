//! Any text is a pose set that is written and read back the same, or an error with its place, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_poses/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
