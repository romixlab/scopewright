//! The corpus of the fuzz target `i2c_lines`, replayed.

use crate::fuzzed::decode;
use crate::made::line;
use std::path::Path;

#[test]
fn the_corpus_of_i2c_lines_decodes() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/i2c_lines");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        decode(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn the_seeds_of_i2c_lines_reach_what_they_are_named_after() {
    let told = |seed: &[u8]| decode(seed).iter().map(line).collect::<Vec<_>>();
    let read = told(include_bytes!("../../../../../fuzz/corpus/i2c_lines/write_read"));
    assert_eq!(read, ["0x08 W 14 R 74 0E"]);
    let ten_bit = told(include_bytes!("../../../../../fuzz/corpus/i2c_lines/ten_bit"));
    assert_eq!(ten_bit, ["0x25A W 01"]);
    let unknown = told(include_bytes!("../../../../../fuzz/corpus/i2c_lines/unknown"));
    assert_eq!(unknown, ["0x50 W : failed: SDA is not known at bit 7 of byte 1 of part 1"]);
    let gap = told(include_bytes!("../../../../../fuzz/corpus/i2c_lines/gap"));
    assert_eq!(gap, ["0x50 W 11: failed: samples are missing before its stop"]);
}
