//! The corpus of the fuzz target `captures`, replayed, and made anew where [WRITE_ENV] says so.

use crate::fuzzed::{Seen, read};
use crate::made::{ANALOG_CSV, DIGITAL_CSV, analog_runs, digital, digital_runs, session};
use std::path::PathBuf;

/// Set to 1, the seeds are written to the corpus.
const WRITE_ENV: &str = "UPDATE_SNAPSHOTS";

/// The seeds by name, each with what is read of it.
fn seeds() -> [(&'static str, Vec<u8>, Seen); 6] {
    let none = Seen::default();
    [
        ("session", session(), Seen { parts: 5, samples: 5, ..none }),
        ("digital_0", digital(1, (0.0, 4e-6), &[1e-6, 2.5e-6]), Seen { runs: 1, ..none }),
        (
            "digital_1",
            digital_runs(&[(0, 1e6, (0.0, 4e-6), &[1e-6]), (1, 1e6, (1e-3, 1.002e-3), &[])]),
            Seen { runs: 2, ..none },
        ),
        ("analog_1", analog_runs(&[(0.0, &[1.0, 2.0]), (1e-3, &[3.0])]), Seen { runs: 2, ..none }),
        ("digital_csv", DIGITAL_CSV.as_bytes().to_vec(), Seen { rows: 4, ..none }),
        ("analog_csv", ANALOG_CSV.as_bytes().to_vec(), Seen { rows: 3, ..none }),
    ]
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/captures")
}

#[test]
fn the_seeds_are_those_that_are_made_here() {
    for (name, seed, seen) in seeds() {
        let path = folder().join(name);
        if std::env::var(WRITE_ENV).is_ok_and(|value| value == "1") {
            std::fs::create_dir_all(folder()).expect("the folder of the corpus");
            std::fs::write(&path, &seed).expect("a file of the corpus");
        }
        assert_eq!(std::fs::read(&path).expect("a file of the corpus"), seed, "{name}: {WRITE_ENV}=1 writes it");
        assert_eq!(read(&seed, 64), seen, "{name}");
    }
}

#[test]
fn the_corpus_of_captures_is_read_in_pieces_of_any_size() {
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        let file = std::fs::read(&path).expect("a file of the corpus");
        let whole = read(&file, file.len().max(1));
        for size in [1, 2, 7, 64] {
            assert_eq!(read(&file, size), whole, "{} in pieces of {size} bytes", path.display());
        }
    }
}

/// Cut at any byte or with any byte changed, a seed is read or refused.
#[test]
fn damaged_seeds_break_no_parser() {
    for (_, seed, _) in seeds() {
        for at in 0..seed.len() {
            read(&seed[..at], 64);
            let mut damaged = seed.clone();
            damaged[at] ^= 0xFF;
            read(&damaged, 64);
        }
    }
}
