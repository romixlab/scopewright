//! The corpus of the fuzz target of each format, replayed, and made anew where [WRITE_ENV] says so.

use crate::fst_files::{self, CHANGES_ALIASED, CHANGES_SIGNED, NAMES_GZIP, NAMES_LZ4, NAMES_LZ4_TWICE, Pack};
use crate::fuzzed::read;
use crate::ghw_files::{self, Order};
use std::path::PathBuf;
use sw_waves::vcd::Counts;
use sw_waves::{FST, GHW, VCD};

/// The formats, by the ids of their readers.
const FORMATS: [&str; 3] = [VCD, FST, GHW];

/// Set to 1, the seeds are written to the corpus.
const WRITE_ENV: &str = "UPDATE_SNAPSHOTS";

/// Every kind of signal, scopes in scopes, a second name and the nine levels.
pub const ALL: &str = "$date a day $end\n$version by hand $end\n$timescale 100 fs $end\n\
$scope module top $end\n$var wire 1 ! clk $end\n$var reg 9 \" bus [8:0] $end\n\
$scope module cpu $end\n$var wire 1 ! clk $end\n$var real 64 # u $end\n$var string 1 $ state $end\n$var event 1 % go $end\n\
$upscope $end\n$upscope $end\n$enddefinitions $end\n\
#0\n$dumpvars\n0!\nbx \"\nr1.5 #\nsIDLE $\nx%\n$end\n\
#10005\n1!\nb01ZXLHWU- \"\n1%\n#20000\n0!\n1!\n$comment nothing 1! $end\nr-2e3 #\nsRUN $\n#30000\n";

/// Bits of an extended file, times that go back, codes that nothing has.
const ODD: &str = "$timescale 1 s $end $var wire 4 ab n $end $var port 1 < p $end $var wire 9999 = w $end $enddefinitions $end \
#5 b10101 ab #3 0ab 1zz pH 6 6 < rnan ab b12 ab ? #9223372036 1ab #9223372037 0ab ";

/// The seeds of `format` by name.
fn seeds(format: &str) -> Vec<(&'static str, Vec<u8>)> {
    let cut = |file: &[u8]| file[..file.len() - 4].to_vec();
    match format {
        VCD => vec![
            ("all", ALL.as_bytes().to_vec()),
            ("cut", cut(ALL.as_bytes())),
            ("odd", ODD.as_bytes().to_vec()),
            ("no_changes", b"$var wire 1 ! a $end $upscope $end $enddefinitions $end".to_vec()),
        ],
        FST => vec![
            ("all", fst_all()),
            ("cut", cut(&fst_all())),
            ("fastlz", fst_files::all((CHANGES_SIGNED, Pack::FastLz), NAMES_LZ4_TWICE, true)),
            ("zlib", fst_files::all((CHANGES_ALIASED, Pack::Zlib), NAMES_GZIP, false)),
            ("whole", fst_files::whole(&fst_all())),
        ],
        GHW => vec![
            ("all", ghw_files::all(Order::Little)),
            ("big_endian", ghw_files::all(Order::Big)),
            ("cut", cut(&ghw_files::all(Order::Little))),
            ("memory", ghw_files::memory()),
        ],
        _ => panic!("no reader {format}"),
    }
}

/// An FST file as most programs write it.
fn fst_all() -> Vec<u8> {
    fst_files::all((CHANGES_SIGNED, Pack::Lz4), NAMES_LZ4, false)
}

fn folder(format: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus").join(format)
}

#[test]
fn the_seeds_are_those_that_are_made_here() {
    for format in FORMATS {
        let folder = folder(format);
        for (name, seed) in seeds(format) {
            let path = folder.join(name);
            if std::env::var(WRITE_ENV).is_ok_and(|value| value == "1") {
                std::fs::create_dir_all(&folder).expect("the folder of the corpus");
                std::fs::write(&path, &seed).expect("a file of the corpus");
            }
            let known = std::fs::read(&path).unwrap_or_default();
            assert!(known == seed, "{} is another: {WRITE_ENV}=1 writes it", path.display());
        }
    }
}

/// Reads each file of the corpus of `format` whole and in pieces, with the same outcome.
fn replay(format: &str) {
    let mut changes = 0;
    for entry in std::fs::read_dir(folder(format)).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        let file = std::fs::read(&path).expect("a file of the corpus");
        let whole = read(format, &file, file.len().max(1));
        for size in [1, 2, 7, 64] {
            assert_eq!(read(format, &file, size), whole, "{} in pieces of {size} bytes", path.display());
        }
        changes += whole.map_or(0, |(changes, _)| changes);
    }
    assert!(changes > 0, "no changes in {}", folder(format).display());
}

#[test]
fn the_corpus_of_vcd_is_read_in_pieces_of_any_size() {
    replay(VCD);
}

#[test]
fn the_corpus_of_fst_is_read_again_with_the_same_outcome() {
    replay(FST);
}

#[test]
fn the_corpus_of_ghw_is_read_in_pieces_of_any_size() {
    replay(GHW);
}

/// A cut file gives its good part: at every byte it reads, and never more changes than the whole file.
#[test]
fn a_file_cut_at_any_byte_is_read_or_refused() {
    let (whole, counts) = read(VCD, ALL.as_bytes(), 64).expect("it reads");
    assert_eq!(counts, Counts::default(), "nothing is wrong with the whole file");
    let changes = ALL.find("#0\n").expect("the changes");
    for end in 0..ALL.len() {
        let read = read(VCD, &ALL.as_bytes()[..end], 64);
        assert_eq!(read.is_ok(), end >= changes - 1, "cut at {end}");
        assert!(read.is_ok_and(|(changes, _)| changes <= whole) || end < changes, "cut at {end}");
    }
}

/// Cuts the file `whole` of `format` at every byte and turns every bit of it: it reads or is refused, and nothing else.
fn damage(format: &str, whole: &[u8]) {
    let (most, counts) = read(format, whole, 64).expect("it reads");
    assert_eq!(counts, Counts::default(), "nothing is wrong with the whole file");
    for end in 0..whole.len() {
        let cut = read(format, &whole[..end], 64);
        assert!(cut.is_err() || cut.is_ok_and(|(changes, _)| changes <= most), "cut at {end}");
        for bit in 0..8 {
            let mut damaged = whole.to_vec();
            damaged[end] ^= 1 << bit;
            // what it checks by itself is enough: it may read or not
            let _ = read(format, &damaged, 64);
        }
    }
}

#[test]
fn a_ghw_file_that_is_cut_or_damaged_anywhere_is_read_or_refused() {
    damage(GHW, &ghw_files::all(Order::Little));
}

#[test]
fn an_fst_file_that_is_cut_or_damaged_anywhere_is_read_or_refused() {
    damage(FST, &fst_all());
}
