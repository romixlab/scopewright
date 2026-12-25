//! The corpus of the fuzz target `csv`, replayed.

use crate::fuzzed::check;
use std::path::Path;

#[test]
fn the_corpus_of_csv_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/csv");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_csv_reaches_a_table() {
    let table = check(include_bytes!("../../../../../fuzz/corpus/csv/bench")).expect("a table");
    assert_eq!(table.columns.first(), Some(&vec!["0.5".to_owned(), "1".into(), "1.5".into()]));
}
