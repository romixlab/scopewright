//! Any text as a list of withdrawn module programs, without a panic, and never two texts for one list.
//! `cargo +nightly fuzz run withdrawn_modules`; the tests of `sw_programs` replay `corpus/withdrawn_modules`.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_programs/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
