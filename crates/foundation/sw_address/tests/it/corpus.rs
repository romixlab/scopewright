//! The corpus of the fuzz target `place`, replayed.

use crate::fuzzed::check;
use std::path::Path;

#[test]
fn the_corpus_of_place_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/place");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_place_reaches_every_part() {
    let place = check(include_bytes!("../../../../../fuzz/corpus/place/whole")).expect("a place");
    assert_eq!(place, crate::whole());
}
