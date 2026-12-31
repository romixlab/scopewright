//! Any bytes read as an MCAP file, each message by the schema in the file, without a panic.
//! `cargo +nightly fuzz run mcap`; the seeds are in `corpus/mcap`, and the tests of `sw_mcap` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_mcap/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
