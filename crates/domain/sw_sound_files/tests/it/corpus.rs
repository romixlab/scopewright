//! The corpus of the fuzz target `sound_files`, replayed: a sound in each format, some cut, damaged or refused.

use crate::fuzzed::check;
use std::path::PathBuf;
use sw_sound_testkit::files::ALL;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/sound_files")
}

#[test]
fn the_corpus_of_sound_files_is_read() {
    let mut inputs = 0;
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        check(&std::fs::read(&path).expect("a file of the corpus"));
        inputs += 1;
    }
    assert!(inputs > 0, "no files in {}", folder().display());
}

#[test]
fn the_seeds_of_sound_files_give_their_samples() {
    for file in ALL {
        let bytes = std::fs::read(folder().join(file.name)).expect("a seed");
        assert_eq!(check(&bytes), Some(u64::from(file.samples.get())), "{}", file.name);
    }
}

// what the fuzzer does, a little of it on every run: the same bytes each time
#[test]
fn damaged_files_are_read_or_refused() {
    for file in ALL {
        let mut state = 0x9e37_79b9_u32;
        let mut random = |max: usize| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as usize % max
        };
        for _ in 0..60 {
            let mut bytes = file.bytes.to_vec();
            for _ in 0..=random(6) {
                // most of what matters stands in the first and the last bytes
                let at = match random(3) {
                    0 => random(bytes.len()),
                    1 => random(bytes.len().min(200)),
                    _ => bytes.len() - 1 - random(bytes.len().min(900)),
                };
                bytes[at] = [0, 0xff, 0x7f, 0x80, random(256) as u8][random(5)];
            }
            bytes.truncate(bytes.len() - random(3) * random(bytes.len() / 3));
            check(&bytes);
        }
    }
}
