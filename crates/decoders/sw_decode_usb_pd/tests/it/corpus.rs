//! The corpus of the fuzz target `usb_pd`, replayed.

use crate::fuzzed::decode;
use std::path::Path;
use sw_items::pd::PdBodyOwned;

#[test]
fn the_corpus_of_usb_pd_decodes() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/usb_pd");
    let mut inputs = 0;
    for entry in std::fs::read_dir(&folder).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        decode(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder.display());
}

#[test]
fn a_seed_of_usb_pd_reaches_the_request() {
    let seed = include_bytes!("../../../../../fuzz/corpus/usb_pd/contract");
    let messages = decode(seed);
    assert!(messages.iter().any(|message| matches!(message.body, PdBodyOwned::Take { .. })), "{messages:?}");
}
