//! A folder on a drive gives its own files and nothing that a link leads to.

use crate::urdf::path;
use exact_units::Bytes;
use std::io::Read;
use std::path::{Path, PathBuf};
use sw_robot::{DiskFolder, Folder, FolderError, Form, Why, read};

const ROBOT: &str = "<robot name='r'><link name='a'><visual><geometry><mesh filename='meshes/a.stl'/></geometry></visual></link></robot>";

/// A folder of this test alone, emptied before.
fn scratch(name: &str) -> PathBuf {
    let at = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sw_robot").join(name);
    if at.exists() {
        std::fs::remove_dir_all(&at).expect("an old scratch folder");
    }
    std::fs::create_dir_all(at.join("robot/meshes")).expect("a scratch folder");
    std::fs::write(at.join("secret.stl"), "secret").expect("a file outside");
    std::fs::write(at.join("robot/r.urdf"), ROBOT).expect("the robot");
    at
}

fn open(at: &Path) -> DiskFolder {
    DiskFolder::open(&at.join("robot")).expect("the folder")
}

#[test]
fn a_mesh_of_the_folder_is_named_and_opened() {
    let at = scratch("plain");
    std::fs::write(at.join("robot/meshes/a.stl"), "solid").expect("a mesh");
    let folder = open(&at);
    assert_eq!(folder.name(), Some("robot"));
    let robot = read(&folder, &path("r.urdf")).expect("a robot").robot;
    let Form::Mesh { path, .. } = &robot.parts()[0].shapes[0].form else {
        panic!("no mesh");
    };
    let mut text = String::new();
    folder.file(path).expect("the mesh").read_to_string(&mut text).expect("its text");
    assert_eq!(text, "solid");
}

#[test]
fn a_file_is_read_up_to_its_limit() {
    let at = scratch("limit");
    std::fs::write(at.join("robot/meshes/a.stl"), "12345").expect("a file");
    let folder = open(&at);
    let read = |most| folder.read(&path("meshes/a.stl"), Bytes::new(most));
    assert_eq!(read(5).expect("five bytes"), b"12345");
    assert!(matches!(read(4), Err(FolderError::TooLarge { .. })));
    assert!(matches!(folder.check(&path("meshes")), Err(FolderError::NotAFile)));
    assert!(matches!(folder.check(&path("meshes/b.stl")), Err(FolderError::Missing)));
    assert!(matches!(folder.check(&path("r.urdf/b.stl")), Err(FolderError::Missing)));
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_folder_is_refused_with_the_name() {
    use std::os::unix::fs::symlink;
    let at = scratch("link");
    symlink("../../secret.stl", at.join("robot/meshes/a.stl")).expect("a link");
    let error = read(&open(&at), &path("r.urdf")).expect_err("a way out");
    assert!(matches!(&error.why, Why::Named { why: FolderError::Outside, .. }), "{error:?}");
    assert!(error.to_string().contains("meshes/a.stl"), "{error}");

    // a folder on the way that is a link leads out as well
    let at = scratch("link_folder");
    std::fs::remove_dir(at.join("robot/meshes")).expect("the empty folder");
    std::fs::create_dir(at.join("elsewhere")).expect("a folder outside");
    std::fs::write(at.join("elsewhere/a.stl"), "secret").expect("a file outside");
    symlink("../elsewhere", at.join("robot/meshes")).expect("a link");
    let folder = open(&at);
    assert!(matches!(folder.check(&path("meshes/a.stl")), Err(FolderError::Outside)));
    assert!(matches!(folder.file(&path("meshes/a.stl")), Err(FolderError::Outside)));
}

#[cfg(unix)]
#[test]
fn a_link_within_the_folder_is_followed() {
    let at = scratch("link_within");
    std::fs::write(at.join("robot/b.stl"), "solid").expect("a mesh");
    std::os::unix::fs::symlink("../b.stl", at.join("robot/meshes/a.stl")).expect("a link");
    assert!(open(&at).check(&path("meshes/a.stl")).is_ok());
}

#[test]
fn a_folder_beside_one_with_a_longer_name_is_another() {
    // "robot-old" starts with "robot", and is not in it
    let at = scratch("beside");
    std::fs::create_dir(at.join("robot-old")).expect("a folder");
    std::fs::write(at.join("robot-old/a.stl"), "old").expect("a file");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("../../robot-old/a.stl", at.join("robot/meshes/a.stl")).expect("a link");
        assert!(matches!(open(&at).check(&path("meshes/a.stl")), Err(FolderError::Outside)));
    }
    assert!(DiskFolder::open(&at.join("nowhere")).is_err());
    assert!(DiskFolder::open(&at.join("secret.stl")).is_err());
}
