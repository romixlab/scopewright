//! The corpus of the fuzz target `logic_stream`: its seeds as made here, and all of it replayed.

use crate::fuzzed_stream::read;
use std::path::PathBuf;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_logic_analyzer::{Level, RawChunkOwned, StreamChunkOwned, TransitionsChunkOwned};
use ww_si::{Count, Index};

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/logic_stream")
}

/// A chunk after its length.
fn part(chunk: &StreamChunkOwned) -> Vec<u8> {
    let chunk = chunk.to_ww_bytes_owned().expect("a chunk encodes");
    let len = u8::try_from(chunk.len()).expect("a short chunk");
    [vec![len], chunk].concat()
}

fn raw(first: u32, data: &[u8]) -> Vec<u8> {
    part(&StreamChunkOwned::Raw(RawChunkOwned {
        first: Index::new(first),
        samples: Count::new(u32::try_from(data.len()).expect("short")),
        data: MaxLen::new(data.to_vec()).expect("short"),
    }))
}

fn edges(channel: u8, (from, to): (u32, u32), edges: &[u32]) -> Vec<u8> {
    part(&StreamChunkOwned::Transitions(TransitionsChunkOwned {
        channel: Index::new(channel),
        level: Level::High,
        from: Index::new(from),
        scanned_to: Index::new(to),
        edges: edges.iter().map(|at| Index::new(*at)).collect(),
    }))
}

/// The seeds with their names and the levels each gives.
fn seeds() -> [(&'static str, Vec<u8>, usize); 4] {
    let lost = |chunks| vec![0, chunks];
    [
        ("raw_wraps", [vec![2, 8], raw(u32::MAX, &[1, 2]), raw(1, &[3])].concat(), 9),
        ("raw_with_a_loss", [vec![2, 8], raw(0, &[1, 2]), lost(1), raw(4, &[3])].concat(), 9),
        ("raw_out_of_order", [vec![2, 8], raw(4, &[1, 2]), raw(4, &[1, 2])].concat(), 6),
        (
            "transitions",
            [
                vec![0x81, 8],
                edges(0, (0, 10), &[2, 3]),
                edges(1, (0, 5), &[4]),
                lost(1),
                edges(1, (8, 10), &[]),
            ]
            .concat(),
            14,
        ),
    ]
}

#[test]
fn the_seeds_of_logic_stream_read_as_made() {
    for (name, bytes, levels) in seeds() {
        assert_eq!(read(&bytes), levels, "{name}");
        let path = folder().join(name);
        if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
            std::fs::create_dir_all(folder()).expect("the folder of the corpus");
            std::fs::write(&path, &bytes).expect("the seed is written");
        }
        assert_eq!(std::fs::read(&path).expect("the seed is in git"), bytes, "{name} is as made here");
    }
}

#[test]
fn the_corpus_of_logic_stream_reads() {
    for entry in std::fs::read_dir(folder()).expect("the corpus is in git") {
        read(&std::fs::read(entry.expect("an entry").path()).expect("a file"));
    }
}
