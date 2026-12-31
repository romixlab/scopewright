//! The corpora of the fuzz targets `mesh_stl`, `mesh_gltf`, `mesh_obj`, `mesh_3mf` and `mesh_dae`: made here, and replayed.

use crate::{fuzzed::check, made};
use std::path::PathBuf;
use sw_mesh::Format;

/// The fuzz target of each format.
const TARGETS: [(&str, Format); 5] = [
    ("mesh_stl", Format::Stl),
    ("mesh_gltf", Format::Gltf),
    ("mesh_obj", Format::Obj),
    ("mesh_3mf", Format::ThreeMf),
    ("mesh_dae", Format::Collada),
];

fn folder(target: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "../../../fuzz/corpus", target].iter().collect()
}

/// The files a fuzzer starts from, by target and name.
fn seeds() -> Vec<(&'static str, &'static str, Vec<u8>)> {
    let json = made::gltf_json("\"uri\": \"box.bin\", ");
    let beside = |text: &str, beside: &[u8]| [text.as_bytes(), &[0], beside].concat();
    let strip =
        json.replacen("\"indices\": 1", "\"indices\": 1, \"mode\": 5", 1)
            .replacen("\"POSITION\": 0", "\"POSITION\": 0, \"NORMAL\": 0", 1);
    let sparse = json.replacen(
        "\"count\": 8",
        "\"count\": 8, \"sparse\": {\"count\": 2, \"indices\": {\"bufferView\": 1, \"componentType\": 5123}, \"values\": {\"bufferView\": 0}}",
        1,
    );
    let nested =
        "<object id=\"3\"><components><component objectid=\"2\" transform=\"1 0 0 0 1 0 0 0 1 9 9 9\"/></components></object></resources>";
    let nested = made::threemf_box()
        .replacen("</resources>", nested, 1)
        .replacen("<item objectid=\"2\"/>", "<item objectid=\"3\"/>", 1);
    vec![
        ("mesh_stl", "binary", made::stl()),
        ("mesh_stl", "text", made::stl_text().into_bytes()),
        ("mesh_gltf", "packed", made::glb(&made::gltf_json(""), &made::gltf_buffer())),
        ("mesh_gltf", "beside", beside(&json, &made::gltf_buffer())),
        ("mesh_gltf", "strip", beside(&strip, &made::gltf_buffer())),
        ("mesh_gltf", "sparse", beside(&sparse, &made::gltf_buffer())),
        ("mesh_obj", "box", beside(made::OBJ, made::MTL.as_bytes())),
        ("mesh_3mf", "package", made::threemf()),
        ("mesh_3mf", "model", made::threemf_box().into_bytes()),
        ("mesh_3mf", "nested", nested.into_bytes()),
        ("mesh_dae", "triangles", made::collada(&made::collada_triangles()).into_bytes()),
        ("mesh_dae", "polygons", made::collada(made::COLLADA_POLYGONS).into_bytes()),
        ("mesh_dae", "strips", made::collada(made::COLLADA_STRIPS).into_bytes()),
    ]
}

#[test]
#[ignore = "writes the corpus into the repository, after a change of the made files"]
fn write_the_seeds() {
    for (target, name, bytes) in seeds() {
        std::fs::create_dir_all(folder(target)).expect("the folder of the corpus");
        std::fs::write(folder(target).join(name), bytes).expect("a file of the corpus");
    }
}

#[test]
fn every_seed_is_a_mesh() {
    for (target, name, bytes) in seeds() {
        let format = TARGETS.iter().find(|(of, _)| *of == target).expect("a target").1;
        assert!(check(format, &bytes).is_some(), "{target}/{name}");
    }
}

/// Reads every file in the corpus of `target`.
fn replay(target: &str, format: Format) {
    let mut meshes = 0;
    for entry in std::fs::read_dir(folder(target)).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        meshes += usize::from(check(format, &std::fs::read(&path).expect("a file of the corpus")).is_some());
    }
    assert!(meshes > 0, "no mesh in the corpus of {target}");
}

#[test]
fn the_corpus_of_mesh_stl_is_read() {
    replay("mesh_stl", Format::Stl);
}

#[test]
fn the_corpus_of_mesh_gltf_is_read() {
    replay("mesh_gltf", Format::Gltf);
}

#[test]
fn the_corpus_of_mesh_obj_is_read() {
    replay("mesh_obj", Format::Obj);
}

#[test]
fn the_corpus_of_mesh_3mf_is_read() {
    replay("mesh_3mf", Format::ThreeMf);
}

#[test]
fn the_corpus_of_mesh_dae_is_read() {
    replay("mesh_dae", Format::Collada);
}
