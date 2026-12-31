//! The corpora of the fuzz targets of this crate, replayed.

use crate::{fuzzed, fuzzed_filter};
use std::path::Path;

/// How many files of the corpus of `target` hold for `check`.
fn replayed(target: &str, check: fn(&[u8]) -> bool) -> usize {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus").join(target);
    let files = std::fs::read_dir(&folder).expect("the corpus");
    files
        .map(|file| check(&std::fs::read(file.expect("a file of the corpus").path()).expect("its bytes")))
        .map(usize::from)
        .sum()
}

#[test]
fn the_corpus_of_capture_request_is_read() {
    assert!(replayed("capture_request", fuzzed::check) > 0, "no request in it");
}

#[test]
fn the_corpus_of_capture_filter_is_read() {
    assert!(replayed("capture_filter", fuzzed_filter::check) > 0, "no filter in it");
}
