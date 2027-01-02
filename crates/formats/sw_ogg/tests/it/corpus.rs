//! The corpus of the fuzz target `ogg`, replayed: tones made by an encoder, one cut, and one of another codec.

use crate::fuzzed::check;
use std::path::PathBuf;

/// The files of the corpus, and the samples each gives.
const SEEDS: [(&str, Option<u64>); 5] = [
    ("opus", Some(12_000)),
    ("opus-stereo", Some(12_000)),
    ("vorbis", Some(11_025)),
    ("vorbis-pages", Some(24_000)),
    ("flac", None),
];

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/ogg")
}

#[test]
fn the_corpus_of_ogg_is_read() {
    let mut inputs = 0;
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder().display());
}

#[test]
fn the_seeds_of_ogg_give_their_samples() {
    for (name, samples) in SEEDS {
        let bytes = std::fs::read(folder().join(name)).expect("a seed");
        assert_eq!(check(&bytes), samples, "{name}");
    }
}
