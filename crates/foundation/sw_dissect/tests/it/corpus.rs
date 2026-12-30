//! The corpus of the fuzz target `dissect`, replayed.

use crate::fuzzed::check;
use std::path::Path;

#[test]
fn the_corpus_of_dissect_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/dissect");
    let mut layers = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        layers += check(&std::fs::read(&path).expect("a file of the corpus"));
    }
    assert!(layers > 0, "no layers in {}", folder.display());
}
