//! Any bytes read as an FST file without a panic.
//! `cargo +nightly fuzz run fst`; the seeds are in `corpus/fst`, and the tests of `sw_waves` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_waves/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    // a file whose definitions do not read is as good as one that does
    let _ = fuzzed::read(sw_waves::FST, data, data.len());
});
