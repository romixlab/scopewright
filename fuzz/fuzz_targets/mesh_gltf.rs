//! Any bytes read as a glTF or GLB file, or refused, without a panic. The seeds are in `corpus/mesh_gltf`, and the tests of `sw_mesh`
//! replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_mesh/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(sw_mesh::Format::Gltf, data);
});
