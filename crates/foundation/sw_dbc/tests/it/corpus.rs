//! The corpus of the fuzz target `dbc`, replayed.

use crate::fuzzed::read;
use std::path::Path;

#[test]
fn the_corpus_of_dbc_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/dbc");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        read(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_dbc_reaches_the_labels() {
    let database = read(include_bytes!("../../../../../fuzz/corpus/dbc/engine"));
    assert_eq!(database.problems, []);
    let names: Vec<_> = database.messages.values().map(|message| message.name.as_str()).collect();
    assert_eq!(names, ["Engine", "Gear"]);
    let (_, _, state) = database.find("Engine.State").expect("the signal");
    assert_eq!(state.labels.len(), 3);
}
