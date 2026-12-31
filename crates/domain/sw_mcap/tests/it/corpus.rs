//! The corpus of the fuzz target `mcap`, replayed.

use crate::fuzzed::read;
use std::path::Path;

#[test]
fn the_corpus_of_mcap_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/mcap");
    let mut messages = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        messages += read(&std::fs::read(&path).expect("a file of the corpus")).0.len();
    }
    assert!(messages > 0, "no messages in {}", folder.display());
}
