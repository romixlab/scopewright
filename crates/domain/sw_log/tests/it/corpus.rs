//! The corpus of the fuzz target `defmt_frame`, replayed.

use crate::fuzzed::read;
use std::path::Path;
use sw_log::lines::What;

#[test]
fn the_corpus_of_defmt_frame_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/defmt_frame");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        read(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_defmt_frame_reaches_a_list() {
    let lines = read(include_bytes!("../../../../../fuzz/corpus/defmt_frame/list"));
    let is_list = |line: &What| matches!(line, What::Message { text, .. } if text == "b\"Hi\" [1, 2, 3]");
    assert!(lines.iter().any(is_list), "{lines:?}");
}
