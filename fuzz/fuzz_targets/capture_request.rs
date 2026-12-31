//! Any arguments given to the capture helper: refused, or a request within its limits that is written as it was read.
//! `cargo +nightly fuzz run capture_request`; the seeds are in `corpus/capture_request`, and the tests of `sw_os_traffic`
//! replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_os_traffic/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
