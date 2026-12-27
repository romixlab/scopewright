//! The corpus of the fuzz target `board`, replayed.

use crate::fuzzed::check;
use std::path::Path;

#[test]
fn the_corpus_of_board_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/board");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_board_reaches_the_named_parts() {
    let picture = check(include_bytes!("../../../../../fuzz/corpus/board/relay")).expect("a picture");
    assert_eq!(picture.parts.len(), 3);
}
