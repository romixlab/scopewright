//! Any bytes read as an OBJ file with its materials, or refused, without a panic. The seeds are in `corpus/mesh_obj`, and the tests of `sw_mesh`
//! replay them.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../crates/foundation/sw_mesh/tests/it/fuzzed.rs"]
mod fuzzed;

fuzz_target!(|data: &[u8]| {
    fuzzed::check(sw_mesh::Format::Obj, data);
});
