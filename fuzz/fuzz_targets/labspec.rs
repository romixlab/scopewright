//! Any bytes read as a spectrum, or refused, without a panic.
//! `cargo +nightly fuzz run labspec`; the seeds are in `corpus/labspec`, and the tests of `sw_import_labspec` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_import_labspec/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
