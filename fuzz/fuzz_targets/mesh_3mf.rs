//! Any bytes read as a 3MF package or the model file in one, or refused, without a panic. The seeds are in `corpus/mesh_3mf`, and the tests of `sw_mesh`
//! replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_mesh/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(sw_mesh::Format::ThreeMf, data);
});
