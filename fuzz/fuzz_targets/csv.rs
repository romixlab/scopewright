//! Any bytes read as a table, or are refused, without a panic and the same however they are cut into pieces.
//! `cargo +nightly fuzz run csv`; the seeds are in `corpus/csv`, and the tests of `sw_import_csv` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_import_csv/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
