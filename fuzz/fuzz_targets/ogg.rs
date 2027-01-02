//! Any bytes read as sound in an Ogg file, or refused, without a panic.
//! `cargo +nightly fuzz run -O ogg`: without `-O` the integers of the Opus decoder, which wrap on damaged files, stop it. The seeds are in `corpus/ogg`, and the tests of `sw_ogg` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_ogg/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
