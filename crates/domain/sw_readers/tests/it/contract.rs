//! Every reader of the app keeps the contract, as one module.

use eventfull_table_testkit::{Sample, check_readers};

/// Comments, a head with units, a column of errors, dates and text, with cells missing and refused.
const TEXT: &str = "# bench 3\n\
    Iout (A),Vout (V),Vout_err,at,note\n\
    0.5,5.01,0.01,2026-12-25 14:03,\n\
    1.0,n/a,0.01,2026-12-25 14:04,warm\n\
    1.5,4.98,,2026-12-25 14:05,\"a, b\"\n";

#[test]
fn the_readers_of_the_app_keep_the_contract() {
    let wide: Vec<u8> = TEXT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let spectrum = include_bytes!("../../../../../fuzz/corpus/labspec/whole");
    let csv = |name, bytes| Sample { reader: "csv", name, bytes };
    let files = [
        csv("bench.csv", TEXT.as_bytes()),
        csv("wide.txt", &wide),
        csv("one", b"5\n"),
        Sample { reader: "labspec-ngs", name: "a.ngs", bytes: spectrum },
    ];
    check_readers(&sw_readers::built_in(), &files, &[]);
}
