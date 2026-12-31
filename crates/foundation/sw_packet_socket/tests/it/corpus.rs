//! The corpus of the fuzz target `capture_ring`, replayed.

use crate::fuzzed::check;
use std::path::Path;
use sw_packet_socket::Broken;

#[test]
fn the_corpus_of_capture_ring_is_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/capture_ring");
    let mut whole = 0;
    let mut broken = Vec::new();
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        match check(&std::fs::read(&path).expect("a file of the corpus")) {
            Ok(packets) => whole += usize::from(packets > 0),
            Err(why) => broken.push(why),
        }
    }
    assert!(whole > 0, "no block with packets in {}", folder.display());
    for why in [Broken::Block, Broken::Frame, Broken::Data, Broken::Time] {
        assert!(broken.contains(&why), "none is refused for {why:?}: {broken:?}");
    }
}
