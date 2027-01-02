//! Any bytes read as a GHW file, in pieces as long as the first byte says, without a panic.
//! `cargo +nightly fuzz run ghw`; the seeds are in `corpus/ghw`, and the tests of `sw_waves` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_waves/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    let size = data.first().map_or(1, |first| usize::from(*first).max(1));
    // a file whose definitions do not read is as good as one that does
    let _ = fuzzed::read(sw_waves::GHW, data, size);
});
