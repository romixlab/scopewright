//! Any text is a register map or an error with its line, without a panic, and a map written again is the same.
//! `cargo +nightly fuzz run regmap_file`; the seeds are in `corpus/regmap_file`, and the tests of `sw_regmap` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_regmap/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
