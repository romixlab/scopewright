//! A robot cannot name a file outside its folder.

use sw_robot::{FilePath, PathFlaw};

fn flaw(path: &str) -> PathFlaw {
    match FilePath::new(path) {
        Ok(path) => panic!("{path:?} is taken"),
        Err(error) => error.flaw,
    }
}

#[test]
fn a_path_inside_the_folder_is_taken() {
    for (text, path) in [
        ("meshes/arm.stl", "meshes/arm.stl"),
        ("./meshes//arm.stl", "meshes/arm.stl"),
        ("meshes\\arm.stl", "meshes/arm.stl"),
        ("a..b/..c.stl", "a..b/..c.stl"),
        ("Größe 2.stl", "Größe 2.stl"),
        ("community.stl", "community.stl"),
    ] {
        assert_eq!(FilePath::new(text).expect(text).as_str(), path);
    }
}

#[test]
fn a_path_out_of_the_folder_is_refused() {
    for path in ["..", "../arm.stl", "meshes/../../arm.stl", "meshes/../arm.stl", "a\\..\\..\\b"] {
        assert_eq!(flaw(path), PathFlaw::Up, "{path}");
    }
    for path in ["/etc/passwd", "\\\\pc\\share\\x", "C:\\x.stl", "c:x.stl", "//pc/x"] {
        assert_eq!(flaw(path), PathFlaw::Absolute, "{path}");
    }
}

#[test]
fn a_name_that_some_system_reads_as_more_is_refused() {
    // Windows drops the dots and spaces at the end, opens devices and reads a stream after the colon
    for path in [
        "a/.. /b",
        "a/.../b",
        "x. ",
        "NUL",
        "meshes/con.stl",
        "com1",
        "LPT9.stl",
        "arm.stl:hidden",
        "a\0b",
        "a\nb",
    ] {
        assert_eq!(flaw(path), PathFlaw::Name, "{path:?}");
    }
    for path in ["", ".", "./"] {
        assert_eq!(flaw(path), PathFlaw::Empty, "{path:?}");
    }
    assert_eq!(flaw(&"a/".repeat(2_000)), PathFlaw::TooLong);
}

#[test]
fn an_error_names_the_file_and_stays_short() {
    let error = FilePath::new("../../secret.stl").expect_err("a way out");
    assert!(error.to_string().contains("../../secret.stl"), "{error}");
    let error = FilePath::new(&"/x".repeat(500)).expect_err("a way out");
    assert!(error.to_string().len() < 250, "{error}");
}
