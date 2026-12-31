//! The corpus of the fuzz target `spi_lines`, replayed.

use crate::fuzzed::decode;
use std::path::Path;

#[test]
fn the_corpus_of_spi_lines_decodes() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/spi_lines");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        decode(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_spi_lines_reaches_a_transfer() {
    let transfers = decode(include_bytes!("../../../../../fuzz/corpus/spi_lines/transfer"));
    assert_eq!(transfers.iter().map(sw_items::spi::SpiTransferOwned::line).collect::<Vec<_>>(), ["out A5, in 00"]);
}
