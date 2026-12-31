//! Any lines of an SPI bus decode to transfers, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/decoders/sw_decode_spi/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::decode(data);
});
