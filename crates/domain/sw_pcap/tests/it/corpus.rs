//! The corpus of the fuzz target `pcap`, replayed.

use crate::fuzzed::read;
use std::path::Path;

#[test]
fn the_corpus_of_pcap_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/pcap");
    let mut packets = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        packets += read(&std::fs::read(&path).expect("a file of the corpus")).0.len();
    }
    assert!(packets > 0, "no packets in {}", folder.display());
}
