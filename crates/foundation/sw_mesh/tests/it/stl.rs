//! STL, binary and text.

use crate::{cut_everywhere, made, parts, read, volume};
use exact_units::Count;
use sw_mesh::{Format, Limits, MemoryFolder, MeshError, Note, Unit, UpAxis};

#[test]
fn a_binary_file_says_no_unit_and_gives_its_size() {
    let mesh = read(Format::Stl, &made::stl()).expect("a box");
    assert_eq!((mesh.unit(), mesh.up()), (None, None));
    assert_eq!(mesh.size_text(), "84 x 20 x 5, no unit in the file");
    let sides = mesh.extent().sides_in(Unit::MILLIMETRE).map(|side| side.get());
    assert!((sides[0] - 0.084).abs() < 1e-12);
    assert_eq!(volume(&mesh), 84.0 * 20.0 * 5.0);
    assert_eq!(parts(&mesh), [("", None, 12)]);
    // the stated normals are zero; those of the triangles count
    assert_eq!(mesh.normals()[0], [0.0, 0.0, -1.0]);
}

#[test]
fn a_text_file_has_the_same_triangles_in_named_parts() {
    let mesh = read(Format::Stl, made::stl_text().as_bytes()).expect("a box");
    let binary = read(Format::Stl, &made::stl()).expect("a box");
    assert_eq!(mesh.positions(), binary.positions());
    assert_eq!(parts(&mesh), [("bottom", None, 2), ("the rest", None, 10)]);
}

#[test]
fn a_binary_file_may_begin_as_a_text_does() {
    let mut bytes = made::stl();
    bytes[..12].copy_from_slice(b"solid facet ");
    assert_eq!(read(Format::Stl, &bytes).expect("a box").triangles().len(), 12);
}

#[test]
fn a_triangle_without_an_area_is_left_out_and_told() {
    let mut bytes = made::stl();
    // the second corner of the first triangle onto its first
    let first: Vec<u8> = bytes[96..108].to_vec();
    bytes[108..120].copy_from_slice(&first);
    let mesh = read(Format::Stl, &bytes).expect("a box");
    assert_eq!(mesh.triangles().len(), 11);
    assert_eq!(mesh.notes(), [Note::NoArea(Count::new(1))]);
}

#[test]
fn a_cut_file_is_refused() {
    let bytes = made::stl();
    assert!(matches!(read(Format::Stl, &bytes[..bytes.len() - 1]), Err(MeshError::Cut(_))));
    assert!(matches!(read(Format::Stl, &bytes[..40]), Err(MeshError::Cut(_))));
    let text = made::stl_text();
    let end = text.rfind("endsolid").expect("the last end");
    assert!(matches!(read(Format::Stl, &text.as_bytes()[..end]), Err(MeshError::Cut(_))));
    cut_everywhere(Format::Stl, &bytes);
    cut_everywhere(Format::Stl, text.as_bytes());
}

#[test]
fn what_is_no_number_is_refused() {
    for bad in [f32::NAN, f32::INFINITY, 1e30] {
        let mut bytes = made::stl();
        bytes[96..100].copy_from_slice(&bad.to_le_bytes());
        assert!(matches!(read(Format::Stl, &bytes), Err(MeshError::TooFar)), "{bad}");
    }
    let text = made::stl_text().replacen("vertex 0e0", "vertex nan", 1);
    let why = read(Format::Stl, text.as_bytes()).expect_err("no number");
    assert_eq!(why.to_string(), "line 4: a number should stand here");
}

#[test]
fn a_huge_number_of_triangles_is_refused_before_any_is_read() {
    let mut bytes = made::stl();
    bytes[80..84].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(matches!(read(Format::Stl, &bytes), Err(MeshError::TooMany { what: "triangles", .. })));
    let few = Limits { triangles_max: Count::new(11), ..Limits::default() };
    for bytes in [made::stl(), made::stl_text().into_bytes()] {
        let read = sw_mesh::read(Format::Stl, &bytes, &MemoryFolder::default(), &few);
        assert!(matches!(read, Err(MeshError::TooMany { what: "triangles", most: 11 })));
    }
}

#[test]
fn a_mesh_is_turned_into_metres_with_z_up() {
    let mesh = read(Format::Stl, &made::stl()).expect("a box");
    let turned = mesh.in_metres(Unit::MILLIMETRE, UpAxis::Y);
    assert_eq!((turned.unit(), turned.up()), (Some(Unit::METRE), Some(UpAxis::Z)));
    assert_eq!(turned.size_text(), "0.084 x 0.005 x 0.02 m");
    assert!((volume(&turned) - 8.4e-6).abs() < 1e-10);
    let turned = mesh.in_metres(Unit::MILLIMETRE, UpAxis::X);
    assert_eq!(turned.size_text(), "0.005 x 0.02 x 0.084 m");
    assert!((volume(&turned) - 8.4e-6).abs() < 1e-10);
}
