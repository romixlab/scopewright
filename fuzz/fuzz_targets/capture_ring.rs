//! Any bytes as a block of the ring that the kernel shares with the capture helper: its packets, each with bytes of its own,
//! or refused. `cargo +nightly fuzz run capture_ring`; the tests of `sw_packet_socket` replay `corpus/capture_ring`.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_packet_socket/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data).ok();
});
