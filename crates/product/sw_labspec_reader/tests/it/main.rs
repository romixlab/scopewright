//! The reader as a program of its own gives what the built-in one gives.

#[path = "../../../../domain/sw_readers/tests/it/labspec/made.rs"]
mod made;

use std::path::Path;

use eventfull_program_testkit::check_program;
use eventfull_reader_module::api::{CONTRACT, ReaderModuleDyn};
use eventfull_reader_module::tables::{BlockOwned, ValuesOwned};
use eventfull_table_client::ReaderClient;
use eventfull_table_testkit::{Sample, check_readers_program, read_all};
use made::{Made, settings};

const PROGRAM: &str = env!("CARGO_BIN_EXE_sw_labspec_reader");

#[test]
fn the_program_keeps_the_contract() {
    let file = Made::full().bytes();
    let sample = Sample { reader: "labspec-ngs", name: "a.ngs", bytes: &file };
    check_readers_program(Path::new(PROGRAM), &[sample], &[]);
}

/// The made files: whole ones, ones whose texts depend on the code page, and ones that are refused.
fn files() -> Vec<Vec<u8>> {
    let mut cyrillic = Made::full();
    cyrillic.name = b"\xcf\xf0\xee\xe1\xe0 5\xb5";
    let mut map = Made::full();
    map.axes.push(b"Y");
    let mut long = Made::full();
    long.points = 16_384;
    let mut twice = Made::new(Vec::new());
    twice.axes = vec![b"Intens", b"Intens"];
    let all = [Made::full(), Made::new(Vec::new()), cyrillic, map, long, twice];
    all.iter().map(Made::bytes).collect()
}

/// Cells as bits, so that two NaN are the same only where they are.
fn bits(blocks: &[BlockOwned]) -> Vec<(u16, Vec<u32>)> {
    let cells = blocks.iter().flat_map(|block| block.columns.iter().map(|cells| (block.table, cells)));
    cells
        .map(|(table, cells)| match &cells.values {
            ValuesOwned::F32(values) => (table, values.iter().map(|v| v.to_bits()).collect()),
            other => panic!("not 32-bit numbers: {other:?}"),
        })
        .collect()
}

/// All a reader gives for a file, or why it refuses it.
fn given(module: &dyn ReaderModuleDyn, file: &[u8], cyrillic: bool) -> String {
    let built_in = sw_readers::built_in().readers().readers;
    let info = built_in.iter().find(|info| info.id == "labspec-ngs").expect("the reader");
    match read_all(module, info, "a.ngs", file, settings(Some(cyrillic))) {
        Ok((found, blocks, rest)) => format!("{found:?}\n{:?}\n{rest:?}", bits(&blocks)),
        Err(error) => format!("refused: {error}"),
    }
}

#[test]
fn the_program_gives_what_the_built_in_reader_gives() {
    let built_in = sw_readers::built_in();
    check_program::<ReaderClient>(Path::new(PROGRAM), &CONTRACT, |program| {
        for (at, file) in files().iter().enumerate() {
            for cyrillic in [false, true] {
                assert_eq!(given(program, file, cyrillic), given(&built_in, file, cyrillic), "file {at}");
            }
        }
    });
}
