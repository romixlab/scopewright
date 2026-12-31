//! Any chunks of a stream of a logic analyzer, some of them lost, read as levels, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/domain/sw_logic/tests/it/fuzzed_stream.rs"]
mod fuzzed_stream;

fuzz_target!(|data: &[u8]| {
    fuzzed_stream::read(data);
});
