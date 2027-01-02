//! FST files by the reader as a module of the app has it.

use crate::fst_files::{
    CHANGES_ALIASED, CHANGES_SIGNED, NAMES_GZIP, NAMES_LZ4, NAMES_LZ4_TWICE, Pack, WIRE, Wave, all, block, changes, header, names, one,
    scope, signal, whole, widths,
};
use crate::recorded::{
    Span, bank, fine_numbers, known, labels, left_out, levels, names as bank_names, notes, numbers, read_as, scopes, starts, steps, texts,
};
use eventfull_table_testkit::Whole;
use sw_waves::FST;

/// A nanosecond in femtoseconds.
const NANO: i64 = 1_000_000;
/// The blocks as most programs write them.
const NEW: (u8, Pack) = (CHANGES_SIGNED, Pack::Lz4);

fn read(file: &[u8]) -> Whole {
    read_as(FST, file, &[]).expect("it reads")
}

/// `spans` with their letters as the tests get them.
fn spans(spans: &[(Span, &str)]) -> Vec<(Span, String)> {
    spans.iter().map(|(span, letters)| (*span, (*letters).to_owned())).collect()
}

/// Why `file` is refused.
fn refusal(file: &[u8]) -> String {
    format!("{:?}", read_as(FST, file, &[]).expect_err("it is refused"))
}

#[test]
fn every_kind_of_signal_stands_at_its_exact_time_however_it_is_packed() {
    let new = all(NEW, NAMES_LZ4, false);
    for file in [
        whole(&new),
        new,
        all((CHANGES_ALIASED, Pack::Zlib), NAMES_GZIP, false),
        all((CHANGES_SIGNED, Pack::FastLz), NAMES_LZ4_TWICE, true),
        all((CHANGES_SIGNED, Pack::None), NAMES_LZ4, true),
    ] {
        let whole = read(&file);
        assert_eq!(
            labels(&whole),
            ["top.clk", "top.bus[8:0]", "top.cpu.u", "top.cpu.state", "top.cpu.go", "top.cpu.rst"]
        );
        // a step is 100 fs, so 10005 steps are 1 ns and 500 fs
        let first = NANO + 500;
        let clk = [
            ((0, NANO), "0"),
            ((first, 2 * NANO), "1"),
            // the glitch at 2 ns has no length and is kept
            ((2 * NANO, 2 * NANO), "0"),
            ((2 * NANO, 3 * NANO), "1"),
        ];
        assert_eq!(levels(&whole, "top.clk"), spans(&clk));
        assert_eq!(levels(&whole, "top.cpu.rst"), spans(&clk), "it has the same changes");
        let bus = [
            // from the values at the start, as its first change is later
            ((0, NANO), "XXXXXXXXX"),
            ((first, 2 * NANO), "01ZXLHWU-"),
            ((2 * NANO + NANO / 2, 3 * NANO), "101001011"),
        ];
        assert_eq!(levels(&whole, "top.bus[8:0]"), spans(&bus));
        assert_eq!(fine_numbers(&whole, "top.cpu.u"), [(0, 1.5), (2 * NANO, -2000.0)]);
        assert_eq!(texts(&whole, "top.cpu.state"), [(0, Some("IDLE".to_owned())), (2 * NANO, Some("RUN".to_owned()))]);
        assert_eq!(texts(&whole, "top.cpu.go"), [(first, None)]);
        assert_eq!(notes(&whole), ["top.cpu.clk is the same signal as top.clk."]);
        assert_eq!(left_out(&whole), [""; 0]);
    }
}

#[test]
fn a_file_of_whole_nanoseconds_is_a_bank_beside_its_numbers() {
    let entries = [
        scope("top"),
        signal(WIRE, "clk", 0),
        signal(WIRE, "bus [3:0]", 0),
        signal(WIRE, "again", 1),
        signal(WIRE, "u", 0),
    ];
    let values = [&b"xxxxx"[..], &1.5_f64.to_le_bytes()].concat();
    let waves = [
        // 1 at the second time, then 0 at the third
        Wave::Own(vec![(1 << 2) | 2, 1 << 2]),
        // a letter for each bit at the third time
        Wave::Own([&[(2 << 1) | 1][..], b"01zx"].concat()),
        Wave::None,
    ];
    let file = [
        header(-9, 0, false),
        widths(&[1, 4, 0]),
        names(NAMES_LZ4, &entries.concat()),
        changes(NEW, (0, &values), &[0, 5, 9], &waves),
    ];
    let whole = read(&file.concat());
    assert_eq!(labels(&whole), ["run.fst", "top.u"]);
    let named = [("top.clk", 0), ("top.bus[3:0]", 1), ("top.again", 0)].map(|(name, signal)| (name.to_owned(), signal));
    assert_eq!(bank_names(&whole), named);
    let told = |steps: &[(i64, &str)]| steps.iter().map(|(at, letters)| (*at, (*letters).to_owned())).collect::<Vec<_>>();
    assert_eq!(steps(&whole, "top.clk"), told(&[(0, "X"), (5, "1"), (9, "0")]));
    assert_eq!(steps(&whole, "top.bus[3:0]"), told(&[(0, "XXXX"), (9, "01ZX")]));
    assert_eq!(numbers(&whole, "top.u"), [(0, 1.5)]);
    let kinds: Vec<_> = bank(&whole).signals.iter().map(|signal| (signal.width.0, signal.type_name.as_str())).collect();
    assert_eq!(kinds, [(1, "wire"), (4, "wire")]);
    assert_eq!(bank(&whole).scopes[0].kind, "module");
    assert_eq!((notes(&whole), left_out(&whole)), (vec![], vec![]));
}

#[test]
fn a_picked_scope_is_taken_in_alone_and_the_list_has_all() {
    let whole = read_as(FST, &all(NEW, NAMES_LZ4, false), &["top.cpu"]).expect("it reads");
    assert_eq!(labels(&whole), ["top.cpu.clk", "top.cpu.u", "top.cpu.state", "top.cpu.go", "top.cpu.rst"]);
    assert_eq!(texts(&whole, "top.cpu.go"), [(NANO + 500, None)]);
    assert_eq!(scopes(&whole).0, [("top".to_owned(), 7), ("top.cpu".to_owned(), 5)]);
}

#[test]
fn a_damaged_block_is_told_and_the_next_one_begins_anew() {
    let good = changes(NEW, (0, b"x"), &[0, 10], &[Wave::Own(vec![0])]);
    let mut bad = changes(NEW, (10, b"0"), &[10, 20], &[Wave::Own(vec![2])]);
    // the length of the times
    let end = bad.len();
    bad[end - 10] ^= 1;
    let last = changes(NEW, (20, b"1"), &[20, 30], &[Wave::None]);
    let whole = read(&one(-9, &[good, bad, last]));
    assert_eq!(steps(&whole, "s"), [(0, "0".to_owned()), (20, "1".to_owned())]);
    assert_eq!(known(&whole), [(0, 30)]);
    assert_eq!(left_out(&whole), ["Damaged places among the changes: 1."]);
}

#[test]
fn a_cut_file_gives_its_good_part_and_says_so() {
    let first = changes(NEW, (0, b"x"), &[0, 10], &[Wave::Own(vec![0])]);
    let second = changes(NEW, (10, b"0"), &[20], &[Wave::Own(vec![2])]);
    let file = one(-9, &[first, second]);
    let whole = read(&file[..file.len() - 4]);
    assert_eq!((steps(&whole, "s"), known(&whole)), (vec![(0, "0".to_owned())], vec![(0, 10)]));
    assert!(left_out(&whole).iter().any(|text| text.contains("as if it were cut")), "{:?}", left_out(&whole));
}

#[test]
fn a_simulation_too_long_for_its_femtoseconds_is_refused_with_the_limit() {
    let to = |last: u64| one(-15, &[changes(NEW, (0, b"x"), &[1, last], &[Wave::Own(vec![2, 4])])]);
    let error = refusal(&to(1 << 63));
    assert!(error.contains("steps of 1 fs") && error.contains("2 h 34 min"), "{error}");
    assert_eq!(starts(&read(&to((1 << 63) - 1)), "s").len(), 3, "the first value and two changes");
}

#[test]
fn what_cannot_be_read_is_refused_with_the_reason() {
    let clock = signal(WIRE, "s", 0);
    for (file, why) in [
        (header(-9, 0, false), "has no list of its signals"),
        (
            [header(-9, 0, false), widths(&[]), names(NAMES_LZ4, &clock)].concat(),
            "names of the file are damaged",
        ),
        ([header(-9, 0, false), widths(&[70_000]), names(NAMES_LZ4, &clock)].concat(), "at most 65535"),
        ([header(-12, 0, false), widths(&[5000]), names(NAMES_LZ4, &clock)].concat(), "at most 4096"),
        ([header(-9, 0, false), widths(&[]), names(NAMES_LZ4, &scope("top"))].concat(), "defines no signals"),
        (one(-18, &[]), "10 to the power of -18"),
        ([header(-9, 0, false), block(3, &[0xff; 16])].concat(), "has no list"),
        ([one(-9, &[]), block(3, &[0xff; 20])].concat(), "too many signals"),
        ([one(-9, &[]), block(6, &[0xff; 20])].concat(), "too many bytes of names"),
        (block(254, &[1; 40]), "packed bytes"),
    ] {
        let error = refusal(&file);
        assert!(error.contains(why), "{error} says {why}");
    }
}

#[test]
fn pauses_and_another_zero_are_told() {
    let file = [
        header(-9, -5, false),
        widths(&[1]),
        names(NAMES_LZ4, &signal(WIRE, "s", 0)),
        // it stops, goes on and stops again
        block(2, &[3, 0, 1, 1, 2, 0, 1]),
        changes(NEW, (0, b"0"), &[0], &[Wave::None]),
    ];
    let whole = read(&file.concat());
    let notes = notes(&whole);
    assert!(notes.iter().any(|text| text.contains("calls the time -5")), "{notes:?}");
    assert!(notes.iter().any(|text| text.starts_with("Pauses") && text.ends_with(": 2.")), "{notes:?}");
}
