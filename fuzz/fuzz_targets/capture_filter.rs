//! Any text given as a capture filter: refused with its place, or a program the kernel takes.
//! `cargo +nightly fuzz run capture_filter`; the seeds are in `corpus/capture_filter`, and the tests of `sw_os_traffic`
//! replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_os_traffic/tests/it/fuzzed_filter.rs"]
mod fuzzed_filter;

fuzz_target!(|data: &[u8]| {
    fuzzed_filter::check(data);
});
