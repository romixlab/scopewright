//! OBJ and its file of materials.

use crate::{cut_everywhere, made, parts, read, solid, volume};
use sw_mesh::{Colour, Format, Limits, MemoryFolder, Mesh, MeshError, Note};

fn with_materials(text: &str, materials: &str) -> Result<Mesh, MeshError> {
    let folder = MemoryFolder {
        files: [("box.mtl".to_owned(), materials.as_bytes().to_vec())].into(),
    };
    sw_mesh::read(Format::Obj, text.as_bytes(), &folder, &Limits::default())
}

#[test]
fn a_box_has_its_colours_and_its_outside() {
    let mesh = with_materials(made::OBJ, made::MTL).expect("a box");
    assert_eq!(mesh.size_text(), "84 x 20 x 5, no unit in the file");
    assert_eq!(volume(&mesh), 8400.0);
    let glass = Some(Colour { r: 0, g: 128, b: 255, a: 128 });
    assert_eq!(parts(&mesh), [("box", solid(255, 0, 0), 2), ("box", glass, 2), ("box", None, 8)]);
    assert_eq!(mesh.notes(), []);
    // four corners are shared by the two triangles of a side with normals
    assert_eq!(mesh.positions().len(), 4 + 4 + 8 * 3);
}

#[test]
fn a_missing_file_of_materials_is_told() {
    let mesh = read(Format::Obj, made::OBJ.as_bytes()).expect("a box");
    let missing = ["box.mtl", "red", "glass"].map(|name| Note::NoMaterial(name.to_owned()));
    assert_eq!(mesh.notes(), missing);
    assert_eq!(mesh.triangles().len(), 12);
}

#[test]
fn a_file_of_materials_outside_of_the_folder_is_refused() {
    for name in ["../box.mtl", "/etc/passwd", "C:\\box.mtl"] {
        let text = made::OBJ.replace("box.mtl", name);
        assert!(matches!(with_materials(&text, made::MTL), Err(MeshError::Outside(_))), "{name}");
    }
}

#[test]
fn a_mistake_is_told_with_its_line() {
    let mistakes = [
        ("v 0 0 0\nv 1 x 0\n", "line 2: three numbers should stand here"),
        ("v 0 0 0\nv 1 nan 0\n", "line 2: three numbers should stand here"),
        ("v 0 0 0\nf 1 2 3\n", "line 2: the file does not have a corner or normal of this face"),
        ("v 0 0 0\nf 1 1\n", "line 2: a face of three corners or more should stand here"),
        ("v 0 0 0\nf 1 1 0.5\n", "line 2: a corner such as 1, 1/2/3 or 1//3 should stand here"),
        ("v 0 0 1e10\n", "a corner lies too far out"),
        ("# nothing\n", "the OBJ file has no triangle with an area"),
    ];
    for (text, told) in mistakes {
        assert_eq!(read(Format::Obj, text.as_bytes()).expect_err("a mistake").to_string(), told);
    }
}

#[test]
fn names_in_other_letters_stay_apart() {
    let text = b"mtllib box.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl \xE4\nf 1 2 3\nusemtl \xF6\nf 1 3 2\n";
    let folder = MemoryFolder {
        files: [("box.mtl".to_owned(), b"newmtl \xE4\nKd 1 0 0\nnewmtl \xF6\nKd 0 1 0\n".to_vec())].into(),
    };
    let mesh = sw_mesh::read(Format::Obj, text, &folder, &Limits::default()).expect("two triangles");
    assert_eq!(parts(&mesh), [("", solid(255, 0, 0), 1), ("", solid(0, 255, 0), 1)]);
}

#[test]
fn a_cut_file_never_panics() {
    cut_everywhere(Format::Obj, format!("{}\0{}", made::OBJ, made::MTL).as_bytes());
}
