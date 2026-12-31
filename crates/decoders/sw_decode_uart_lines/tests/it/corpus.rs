//! The corpus of the fuzz target `uart_lines`, replayed.

use crate::fuzzed::decode;
use std::path::Path;

#[test]
fn the_corpus_of_uart_lines_decodes() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/uart_lines");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        decode(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_uart_lines_reaches_a_character() {
    let characters = decode(include_bytes!("../../../../../fuzz/corpus/uart_lines/character"));
    assert_eq!(characters.iter().map(|chunk| chunk.bytes.to_vec()).collect::<Vec<_>>(), [b"A"]);
}
