//! Any bytes read as a capture of packets, or are refused, without a panic.
//! `cargo +nightly fuzz run pcap`; the seeds are in `corpus/pcap`, and the tests of `sw_pcap` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_pcap/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::read(data);
});
