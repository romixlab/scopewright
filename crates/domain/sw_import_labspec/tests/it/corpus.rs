//! The corpus of the fuzz target `labspec`, replayed. Its seeds are files of the [writer](crate::writer).

use std::path::PathBuf;

use crate::fuzzed::check;
use crate::writer::{File, acq};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/labspec")
}

/// The seeds the writer makes, and whether each is a spectrum.
fn seeds() -> [(&'static str, Vec<u8>, bool); 4] {
    let whole = File::full().bytes();
    let half = whole.iter().take(whole.len() / 2).copied().collect();
    let mut map = File::new(vec![acq()]);
    map.axes.push(b"Y");
    [
        ("whole", whole, true),
        ("bare", File::new(Vec::new()).bytes(), true),
        ("half", half, false),
        ("three_axes", map.bytes(), false),
    ]
}

#[test]
fn the_corpus_of_labspec_is_read() {
    let mut inputs = 0;
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder().display());
}

/// `UPDATE_SNAPSHOTS=1` writes the seeds again after a change of the writer.
#[test]
fn the_seeds_of_labspec_are_the_writers() {
    for (name, bytes, is_spectrum) in seeds() {
        let path = folder().join(name);
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(&path, &bytes).expect("a seed written");
        }
        assert!(std::fs::read(&path).expect("a seed") == bytes, "{name} is not what the writer makes");
        assert_eq!(check(&bytes).is_some(), is_spectrum, "{name}");
    }
}
