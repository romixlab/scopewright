//! Any log of a PD controller decodes to messages, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/decoders/sw_decode_usb_pd/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::decode(data);
});
