//! The corpus of the fuzz target `withdrawn_modules`, replayed: lists that read, and some that do not.

use crate::fuzzed::check;
use std::path::PathBuf;

/// The files of the corpus, and the number of the list each holds.
const SEEDS: [(&str, Option<&str>); 6] = [
    ("none", Some("1")),
    ("one", Some("2")),
    ("two", Some("18446744073709551615")),
    ("twice", None),
    ("cut", None),
    ("module", None),
];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/withdrawn_modules")
}

#[test]
fn the_corpus_of_withdrawn_modules_is_read() {
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
    }
}

#[test]
fn the_seeds_of_withdrawn_modules_give_their_numbers() {
    for (name, number) in SEEDS {
        let bytes = std::fs::read(folder().join(name)).expect("a seed");
        assert_eq!(check(&bytes).as_deref(), number, "{name}");
    }
}
