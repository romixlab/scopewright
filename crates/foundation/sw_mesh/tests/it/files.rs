//! Files on the disk, and what a mesh file may name beside it.

use crate::made;
use exact_units::Bytes;
use std::fs;
use sw_mesh::{DiskFolder, Folder as _, Format, InnerPath, Limits, MeshError, read_file};

#[test]
fn the_format_is_told_by_the_name_or_by_the_first_bytes() {
    let names = [
        ("a.STL", Format::Stl),
        ("b.glb", Format::Gltf),
        ("b.gltf", Format::Gltf),
        ("c.obj", Format::Obj),
        ("d.x.3mf", Format::ThreeMf),
        ("e.dae", Format::Collada),
    ];
    for (name, format) in names {
        assert_eq!(Format::of(name, b""), Some(format), "{name}");
        assert_eq!(Format::of_name(name), Some(format), "{name}");
    }
    for other in ["files/models/arm.urdf", "files/notes", "download"] {
        assert_eq!(Format::of_name(other), None, "{other}");
    }
    assert_eq!(Format::of("download", &made::stl()), Some(Format::Stl));
    assert_eq!(Format::of("download", made::stl_text().as_bytes()), Some(Format::Stl));
    assert_eq!(Format::of("download", b"glTF\x02"), Some(Format::Gltf));
    assert_eq!(Format::of("download", made::collada("").as_bytes()), Some(Format::Collada));
    assert_eq!(Format::of("notes.txt", b"solid advice"), None);
}

#[test]
fn a_file_is_read_with_those_beside_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("box.gltf");
    fs::write(&path, made::gltf_json("\"uri\": \"parts/box.bin\", ")).expect("a file");
    assert!(matches!(read_file(&path, &Limits::default()), Err(MeshError::File { .. })));
    fs::create_dir(folder.path().join("parts")).expect("a folder");
    fs::write(folder.path().join("parts/box.bin"), made::gltf_buffer()).expect("a file");
    assert_eq!(read_file(&path, &Limits::default()).expect("a box").triangles().len(), 12);
    let few = Limits { file_max: Bytes::new(100), ..Limits::default() };
    assert!(matches!(read_file(&path, &few), Err(MeshError::File { .. })));
}

#[test]
fn a_folder_is_no_file() {
    let folder = tempfile::tempdir().expect("a folder");
    fs::create_dir(folder.path().join("box.stl")).expect("a folder");
    assert!(matches!(read_file(&folder.path().join("box.stl"), &Limits::default()), Err(MeshError::File { .. })));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_is_refused() {
    let around = tempfile::tempdir().expect("a folder");
    let inside = around.path().join("inside");
    fs::create_dir(&inside).expect("a folder");
    fs::write(around.path().join("secret"), "secret").expect("a file");
    fs::write(inside.join("plain"), "plain").expect("a file");
    std::os::unix::fs::symlink("../secret", inside.join("out")).expect("a link");
    std::os::unix::fs::symlink("plain", inside.join("in")).expect("a link");
    let folder = DiskFolder::new(&inside).expect("a folder");
    let read = |name| folder.read(&InnerPath::new(name).expect("a name"), Bytes::new(100));
    assert_eq!(read("out").expect_err("a way out").kind(), std::io::ErrorKind::PermissionDenied);
    assert_eq!(read("in").expect("a file"), b"plain");
    assert_eq!(
        folder.read(&InnerPath::new("plain").expect("a name"), Bytes::new(4)).expect_err("too long").kind(),
        std::io::ErrorKind::FileTooLarge
    );
}
