//! Any text as a filter over any frame, without a panic, with each error at a place in the text, and never a filter that
//! agrees with its opposite. `cargo +nightly fuzz run net_filter`; the tests of `sw_net` replay `corpus/net_filter`.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_net/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
