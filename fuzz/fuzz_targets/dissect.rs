//! Any bytes dissected as a frame of any link type, without a panic and without a word of what lies outside the frame.
//! `cargo +nightly fuzz run dissect`; the seeds are in `corpus/dissect`, and the tests of `sw_dissect` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_dissect/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
