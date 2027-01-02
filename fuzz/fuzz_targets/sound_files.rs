//! Any bytes read as a sound file of any format, or refused, without a panic.
//! `cargo +nightly fuzz run -O sound_files`: without `-O` the integers of the Opus decoder, which wrap on damaged files, stop it. The seeds are in `corpus/sound_files`, and the tests of `sw_sound_files` replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/formats/sw_sound_files/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(data);
});
