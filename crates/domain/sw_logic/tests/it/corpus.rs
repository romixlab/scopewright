//! The corpus of the fuzz target `logic_chunks`: its seeds as made here, and all of it replayed.

use crate::fuzzed::read;
use std::path::PathBuf;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_logic_analyzer::{Level, RawChunkOwned, TransitionsChunkOwned};
use ww_si::{Count, Index};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/logic_chunks")
}

/// A capture as the target reads one: the head, then each chunk after its length.
fn seed(head: [u8; 4], chunks: &[Vec<u8>]) -> Vec<u8> {
    let mut all = head.to_vec();
    for chunk in chunks {
        all.push(u8::try_from(chunk.len()).expect("a short chunk"));
        all.extend_from_slice(chunk);
    }
    all
}

fn raw_chunk(first: u32, data: &[u8]) -> Vec<u8> {
    let chunk = RawChunkOwned {
        first: Index::new(first),
        samples: Count::new(u32::try_from(data.len()).expect("short")),
        data: MaxLen::new(data.to_vec()).expect("short"),
    };
    chunk.to_ww_bytes_owned().expect("a chunk encodes")
}

fn edges(channel: u8, (from, to): (u32, u32), edges: &[u32]) -> Vec<u8> {
    let chunk = TransitionsChunkOwned {
        channel: Index::new(channel),
        level: Level::High,
        from: Index::new(from),
        scanned_to: Index::new(to),
        edges: edges.iter().map(|at| Index::new(*at)).collect(),
    };
    chunk.to_ww_bytes_owned().expect("a chunk encodes")
}

/// The seeds with their names and the levels each gives.
fn seeds() -> [(&'static str, Vec<u8>, usize); 4] {
    [
        ("raw", seed([2, 8, 7, 0], &[raw_chunk(0, &[1, 2, 3, 4]), raw_chunk(4, &[5, 6, 7, 0])]), 24),
        ("raw_out_of_order", seed([2, 8, 7, 0], &[raw_chunk(0, &[1, 2]), raw_chunk(1, &[5])]), 6),
        (
            "transitions",
            seed([0x81, 0, 9, 0], &[edges(0, (0, 10), &[2, 3]), edges(1, (0, 5), &[4]), edges(1, (5, 10), &[])]),
            20,
        ),
        ("an_edge_twice", seed([0x80, 0, 9, 0], &[edges(0, (0, 5), &[2]), edges(0, (5, 10), &[7, 7])]), 5),
    ]
}

#[test]
fn the_seeds_of_logic_chunks_read_as_made() {
    for (name, bytes, levels) in seeds() {
        assert_eq!(read(&bytes), levels, "{name}");
        let path = folder().join(name);
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::write(&path, &bytes).expect("the seed is written");
        }
        assert_eq!(std::fs::read(&path).expect("the seed is in git"), bytes, "{name} is as made here");
    }
}

#[test]
fn the_corpus_of_logic_chunks_reads() {
    for entry in std::fs::read_dir(folder()).expect("the corpus is in git") {
        read(&std::fs::read(entry.expect("an entry").path()).expect("a file"));
    }
}
