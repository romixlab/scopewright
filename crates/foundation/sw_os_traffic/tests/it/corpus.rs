//! The corpus of the fuzz target `capture_request`, replayed.

use crate::fuzzed::check;
use std::path::Path;

#[test]
fn the_corpus_of_capture_request_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/capture_request");
    let mut requests = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        requests += usize::from(check(&std::fs::read(&path).expect("a file of the corpus")));
    }
    assert!(requests > 0, "no requests in {}", folder.display());
}
