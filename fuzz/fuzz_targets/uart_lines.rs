//! Any line of a UART decodes to characters, without a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/decoders/sw_decode_uart_lines/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::decode(data);
});
