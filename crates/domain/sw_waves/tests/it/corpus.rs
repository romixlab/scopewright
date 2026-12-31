//! The corpus of the fuzz target `vcd`, replayed, and made anew where [WRITE_ENV] says so.

use crate::fuzzed::read;
use std::path::PathBuf;
use sw_waves::vcd::Counts;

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

/// The seeds by name.
fn seeds() -> [(&'static str, Vec<u8>); 4] {
    let cut = ALL.len() - 4;
    [
        ("all", ALL.as_bytes().to_vec()),
        ("cut", ALL.as_bytes()[..cut].to_vec()),
        ("odd", ODD.as_bytes().to_vec()),
        ("no_changes", b"$var wire 1 ! a $end $upscope $end $enddefinitions $end".to_vec()),
    ]
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/vcd")
}

#[test]
fn the_seeds_are_those_that_are_made_here() {
    for (name, seed) in seeds() {
        let path = folder().join(name);
        if std::env::var(WRITE_ENV).is_ok_and(|value| value == "1") {
            std::fs::create_dir_all(folder()).expect("the folder of the corpus");
            std::fs::write(&path, &seed).expect("a file of the corpus");
        }
        assert_eq!(std::fs::read(&path).expect("a file of the corpus"), seed, "{name}: {WRITE_ENV}=1 writes it");
    }
}

#[test]
fn the_corpus_of_vcd_is_read_in_pieces_of_any_size() {
    let mut changes = 0;
    for entry in std::fs::read_dir(folder()).expect("the corpus") {
        let path = entry.expect("a file of the corpus").path();
        let file = std::fs::read(&path).expect("a file of the corpus");
        let whole = read(&file, file.len().max(1));
        for size in [1, 2, 7, 64] {
            assert_eq!(read(&file, size), whole, "{} in pieces of {size} bytes", path.display());
        }
        changes += whole.map_or(0, |(changes, _)| changes);
    }
    assert!(changes > 0, "no changes in {}", folder().display());
}

/// A cut file gives its good part: at every byte it reads, and never more changes than the whole file.
#[test]
fn a_file_cut_at_any_byte_is_read_or_refused() {
    let (whole, counts) = read(ALL.as_bytes(), 64).expect("it reads");
    assert_eq!(counts, Counts::default(), "nothing is wrong with the whole file");
    let changes = ALL.find("#0\n").expect("the changes");
    for end in 0..ALL.len() {
        let read = read(&ALL.as_bytes()[..end], 64);
        assert_eq!(read.is_ok(), end >= changes - 1, "cut at {end}");
        assert!(read.is_ok_and(|(changes, _)| changes <= whole) || end < changes, "cut at {end}");
    }
}
