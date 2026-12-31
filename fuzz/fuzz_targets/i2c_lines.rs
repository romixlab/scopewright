//! Any lines of an I2C bus decode to calls, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/decoders/sw_decode_i2c_lines/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::decode(data);
});
