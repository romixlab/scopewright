//! Any bytes read as a capture of sigrok or an export of Logic 2, in pieces as long as the first byte says, without a panic.
//! `cargo +nightly fuzz run captures`; the seeds are in `corpus/captures`, and the tests of `sw_captures` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_captures/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    let size = data.first().map_or(1, |first| usize::from(*first).max(1));
    // what it finds is of no interest, only that it ends
    let _ = fuzzed::read(data, size);
});
