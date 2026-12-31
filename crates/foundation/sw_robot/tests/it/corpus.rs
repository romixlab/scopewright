//! The corpora of the fuzz targets, replayed.

use crate::fuzzed::check;
use std::path::Path;

fn replay(target: &str) {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus").join(target);
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn the_corpus_of_urdf_is_read() {
    replay("urdf");
}

#[test]
fn a_seed_of_urdf_is_a_robot() {
    let robot = check(include_bytes!("../../../../../fuzz/corpus/urdf/arm")).expect("a robot");
    assert_eq!((robot.parts().len(), robot.joints().len()), (5, 4));
}

#[test]
fn the_corpus_of_mjcf_is_read() {
    replay("mjcf");
}

#[test]
fn a_seed_of_mjcf_is_a_robot() {
    let robot = check(include_bytes!("../../../../../fuzz/corpus/mjcf/arm")).expect("a robot");
    // the world, four bodies and one part between two joints of a body
    assert_eq!((robot.parts().len(), robot.joints().len()), (6, 5));
}

#[test]
fn the_corpus_of_sdf_is_read() {
    replay("sdf");
}

#[test]
fn a_seed_of_sdf_is_a_robot() {
    let robot = check(include_bytes!("../../../../../fuzz/corpus/sdf/arm")).expect("a robot");
    // the world, five links and one part between the two joints of a universal one; the screw is two joints as well
    assert_eq!((robot.parts().len(), robot.joints().len()), (8, 7));
}
