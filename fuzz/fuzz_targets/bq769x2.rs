//! The BQ769x2 decoder on calls made of the fuzzer's bytes: nothing on a bus may make it panic. Run it with
//! `cargo +nightly fuzz run bq769x2`; the seeds are in `corpus/bq769x2`, and the decoder's own tests replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/decoders/sw_decode_bq769x2/tests/it/script.rs"]
mod script;

fuzz_target!(|bytes: &[u8]| {
    script::run(bytes);
});
