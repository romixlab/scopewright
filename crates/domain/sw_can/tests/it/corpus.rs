//! The corpus of the fuzz target `can_log`, replayed.

use crate::fuzzed::read;
use std::path::Path;

#[test]
fn the_corpus_of_can_log_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/can_log");
    let mut files = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        read(&std::fs::read(entry.expect("a file of the corpus").path()).expect("a file of the corpus"));
        files += 1;
    }
    assert!(files >= 2, "the corpus holds a log of each format");
    assert_eq!(read(include_bytes!("../../../../../fuzz/corpus/can_log/candump")), 5);
}
