//! glTF as text and as GLB.

use crate::{cut_everywhere, made, parts, read, solid, volume};
use base64::Engine as _;
use exact_units::{Bytes, Count};
use sw_mesh::{Format, Limits, MemoryFolder, Mesh, MeshError, Note, Unit, UpAxis};

/// The box as GLB.
fn glb() -> Vec<u8> {
    made::glb(&made::gltf_json(""), &made::gltf_buffer())
}

/// The box as glTF with its numbers at the address `uri`, and a file `my box.bin` beside it.
fn with_address(uri: &str) -> Result<Mesh, MeshError> {
    let folder = MemoryFolder { files: [("my box.bin".to_owned(), made::gltf_buffer())].into() };
    let json = made::gltf_json(&format!("\"uri\": \"{uri}\", "));
    sw_mesh::read(Format::Gltf, json.as_bytes(), &folder, &Limits::default())
}

/// The box as GLB with `old` in its JSON made `new`.
fn changed(old: &str, new: &str) -> Result<Mesh, MeshError> {
    let json = made::gltf_json("");
    assert!(json.contains(old), "{old} is not in the file");
    read(Format::Gltf, &made::glb(&json.replacen(old, new, 1), &made::gltf_buffer()))
}

#[test]
fn a_packed_box_is_in_metres_with_y_up() {
    let mesh = read(Format::Gltf, &glb()).expect("a box");
    assert_eq!((mesh.unit(), mesh.up()), (Some(Unit::METRE), Some(UpAxis::Y)));
    assert_eq!(mesh.size_text(), "0.084 x 0.02 x 0.005 m");
    assert!((volume(&mesh) - 8.4e-6).abs() < 1e-10);
    assert_eq!(parts(&mesh), [("box", solid(255, 0, 0), 12)]);
    assert_eq!(mesh.notes(), []);
}

#[test]
fn the_numbers_may_be_in_a_file_or_in_the_address() {
    let inside = format!(
        "data:application/octet-stream;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(made::gltf_buffer())
    );
    let packed = read(Format::Gltf, &glb()).expect("a box");
    assert_eq!(with_address("my%20box.bin").expect("a box"), packed);
    assert_eq!(with_address(&inside).expect("a box"), packed);
}

#[test]
fn no_file_outside_of_the_folder_is_named() {
    for uri in [
        "../my box.bin",
        "/my box.bin",
        "a/../../my box.bin",
        "%2e%2e/my box.bin",
        "file:///my box.bin",
        "https://a.example/b.bin",
    ] {
        assert!(matches!(with_address(uri), Err(MeshError::Outside(_))), "{uri}");
    }
    assert!(matches!(with_address("other.bin"), Err(MeshError::File { .. })));
}

#[test]
fn a_mirror_and_a_matrix_keep_the_outside_out() {
    for place in [
        r#""scale": [-0.001, 0.001, 0.001]"#,
        r#""matrix": [0.001,0,0,0, 0,0.001,0,0, 0,0,-0.001,0, 0.05,0.06,0.07,1]"#,
        r#""rotation": [1, 0, 0, 1], "scale": [0.001, 0.001, 0.001]"#,
    ] {
        let mesh = changed(r#""scale": [0.001, 0.001, 0.001]"#, place).expect("a box");
        assert!((volume(&mesh) - 8.4e-6).abs() < 1e-10, "{place}: {}", volume(&mesh));
    }
}

#[test]
fn normals_of_the_file_turn_with_their_part() {
    // the corners serve as their own normals, which only have to point somewhere
    let json = made::gltf_json("").replacen(r#""POSITION": 0"#, r#""POSITION": 0, "NORMAL": 0"#, 1).replacen(
        r#""scale": [0.001, 0.001, 0.001]"#,
        r#""rotation": [0, 0, 1, 1]"#,
        1,
    );
    let mesh = read(Format::Gltf, &made::glb(&json, &made::gltf_buffer())).expect("a box");
    assert_eq!(mesh.positions().len(), 8);
    // the corner at 84, 0, 0 after a quarter turn about z
    let corner = mesh
        .positions()
        .iter()
        .position(|[x, y, z]| x.abs() < 1e-3 && *y > 83.0 && *z < 1.0)
        .expect("the corner");
    let [x, y, z] = mesh.normals()[corner];
    assert!(x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6 && z.abs() < 1e-6, "{x} {y} {z}");
}

#[test]
fn what_is_not_in_the_mesh_is_told() {
    let notes = |old, new| changed(old, new).expect("a box").notes().to_vec();
    assert_eq!(notes(r#""POSITION": 0"#, r#""POSITION": 0, "COLOR_0": 0"#), [Note::FineColours]);
    assert_eq!(
        notes(r#""baseColorFactor""#, r#""baseColorTexture": {"index": 0}, "baseColorFactor""#),
        [Note::Pictures]
    );
    assert_eq!(notes(r#""scene": 0"#, r#""scene": 0, "animations": [{}]"#), [Note::AtRest]);
    let lines = changed(r#""primitives": ["#, r#""primitives": [{"attributes": {"POSITION": 0}, "mode": 1}, "#).expect("a box");
    assert_eq!(lines.notes(), [Note::PointsAndLines]);
}

#[test]
fn sparse_elements_take_the_place_of_others() {
    let sparse = r#""count": 8, "sparse": {"count": 1, "indices": {"bufferView": 1, "byteOffset": 2, "componentType": 5123},
        "values": {"bufferView": 0, "byteOffset": 0}}"#;
    // the third corner, the second index of the first triangle, moves to zero: a corner of the top stays
    let mesh = changed(r#""count": 8"#, sparse).expect("a box with a corner pulled in");
    assert!(volume(&mesh) < 8.3e-6, "{}", volume(&mesh));
}

#[test]
fn damage_is_refused() {
    let damages = [
        (r#""version": "2.0""#, r#""version": "1.0""#),
        (r#""scene": 0"#, r#""scene": 0, "extensionsRequired": ["KHR_draco_mesh_compression"]"#),
        (r#""scene": 0"#, r#""scene": 7"#),
        (r#""children": [1]"#, r#""children": [0]"#),
        (r#""children": [1]"#, r#""children": [9]"#),
        (r#""mesh": 0"#, r#""mesh": 4294967295"#),
        (r#""POSITION": 0"#, r#""POSITION": 1"#),
        (r#""count": 8"#, r#""count": 7"#),
        (r#""count": 8"#, r#""count": 0"#),
        (r#""count": 36"#, r#""count": 18446744073709551615"#),
        (r#""count": 36"#, r#""count": 4000000000"#),
        (r#""count": 36"#, r#""count": 39"#),
        (r#""count": 36"#, r#""count": 35"#),
        (r#""byteOffset": 96"#, r#""byteOffset": 18446744073709551615"#),
        (r#""byteLength": 72"#, r#""byteLength": 73"#),
        (r#""byteLength": 168"#, r#""byteLength": 1680"#),
        (r#""scale": [0.001, 0.001, 0.001]"#, r#""scale": [1e300, 1, 1]"#),
        (r#""scale": [0.001, 0.001, 0.001]"#, r#""rotation": [0, 0, 0, 0]"#),
        ("5126", "5130"),
    ];
    for (old, new) in damages {
        let read = changed(old, new);
        // a box of no corners is Empty or Missing: never a mesh
        assert!(read.is_err(), "{new}: {read:?}");
    }
    cut_everywhere(Format::Gltf, &glb());
}

#[test]
fn a_node_reached_by_too_many_ways_is_refused() {
    // twenty levels, each of which holds the next twice: a million boxes
    let node = |k: usize| format!(r#"{{"children": [{}, {}]}}"#, k + 1, k + 1);
    let nodes: Vec<String> = (0..20).map(node).chain([r#"{"mesh": 0}"#.to_owned()]).collect();
    let json = made::gltf_json("");
    let from = json.find("\"nodes\": [{\"name\"").expect("the nodes");
    let to = from + json[from..].find("\n\"meshes\"").expect("the end of the nodes");
    let json = format!("{}\"nodes\": [{}],{}", &json[..from], nodes.join(","), &json[to..]);
    let read = read(Format::Gltf, &made::glb(&json, &made::gltf_buffer()));
    assert!(matches!(read, Err(MeshError::TooMany { .. })), "{read:?}");
}

#[test]
fn a_list_of_many_entries_is_refused() {
    let many = vec!["{}"; 70_000].join(",");
    let read = changed(r#""scene": 0"#, &format!(r#""scene": 0, "animations": [{many}]"#));
    assert!(matches!(read, Err(MeshError::Json(_))));
}

#[test]
fn files_beside_it_count_towards_the_limit() {
    let folder = MemoryFolder { files: [("my box.bin".to_owned(), made::gltf_buffer())].into() };
    let json = made::gltf_json("\"uri\": \"my box.bin\", ");
    let read = |file_max: usize| {
        let limits = Limits { file_max: Bytes::new(file_max as u64), ..Limits::default() };
        sw_mesh::read(Format::Gltf, json.as_bytes(), &folder, &limits)
    };
    assert!(read(json.len() + 168).is_ok());
    assert!(matches!(read(json.len() + 167), Err(MeshError::TooLong { .. })));
    assert!(matches!(read(json.len() - 1), Err(MeshError::TooLong { what: "the file", .. })));
    let few = Limits { parts_max: Count::new(0), ..Limits::default() };
    assert!(matches!(
        sw_mesh::read(Format::Gltf, &glb(), &folder, &few),
        Err(MeshError::TooMany { what: "parts", .. })
    ));
}
