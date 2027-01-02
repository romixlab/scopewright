//! GHW files by the reader as a module of the app has it.

use crate::ghw_files::{ARRAY, File, HIGH, LOW, Order, PART_ARRAY, WHOLE, all, memory, signed, whole, with_types};
use crate::recorded::{Span, bank, fine_numbers, known, labels, left_out, levels, names, notes, numbers, read_as, scopes, steps, texts};
use eventfull_table_testkit::Whole;
use sw_waves::GHW;

/// A nanosecond in femtoseconds.
const NANO: i64 = 1_000_000;

fn read(file: &[u8]) -> Whole {
    read_as(GHW, file, &[]).expect("it reads")
}

/// `spans` with their letters as the tests get them.
fn spans(spans: &[(Span, &str)]) -> Vec<(Span, String)> {
    spans.iter().map(|(span, letters)| (*span, (*letters).to_owned())).collect()
}

#[test]
fn every_kind_of_signal_stands_at_its_exact_time() {
    for order in [Order::Little, Order::Big] {
        let whole = read(&all(order));
        let names = [
            "top.clk",
            "top.bus[7:0]",
            "top.cpu.u",
            "top.cpu.state",
            "top.cpu.r.valid",
            "top.cpu.r.data[7:0]",
        ];
        assert_eq!(labels(&whole), [&names[..], &["top.cpu.n", "top.cpu.go", "top.cpu.g(3).b"]].concat());
        let first = NANO + 500;
        let clk = [
            ((0, NANO), "0"),
            ((first, 2 * NANO), "1"),
            ((2 * NANO, 3 * NANO), "0"),
            ((3 * NANO, 3 * NANO), "1"),
        ];
        assert_eq!(levels(&whole, "top.clk"), spans(&clk));
        let bus = [
            ((0, NANO), "XXXXXXXX"),
            ((first, 3 * NANO), "01ZXLHW-"),
            ((3 * NANO, 3 * NANO), "00000000"),
        ];
        assert_eq!(levels(&whole, "top.bus[7:0]"), spans(&bus));
        let data = [((0, 2 * NANO), "11111111"), ((2 * NANO, 3 * NANO), "11111110")];
        assert_eq!(levels(&whole, "top.cpu.r.data[7:0]"), spans(&data));
        assert_eq!(levels(&whole, "top.cpu.go"), spans(&[((0, 3 * NANO), "0"), ((3 * NANO, 3 * NANO), "1")]));
        assert_eq!(fine_numbers(&whole, "top.cpu.u"), [(0, 1.5), (2 * NANO, -2000.0), (3 * NANO, -2000.0)]);
        assert_eq!(fine_numbers(&whole, "top.cpu.n"), [(0, -70.0), (3 * NANO, 700.0)]);
        assert_eq!(texts(&whole, "top.cpu.state"), [(0, Some("idle".to_owned())), (2 * NANO, Some("run".to_owned()))]);
        assert_eq!(notes(&whole), ["top.cpu.clk is the same signal as top.clk."]);
        assert_eq!(left_out(&whole), [""; 0]);
    }
}

#[test]
fn a_file_that_changes_at_whole_nanoseconds_alone_is_a_bank() {
    // the file counts femtoseconds, as every one does
    let whole = read(&whole());
    assert_eq!(labels(&whole), ["run.ghw", "top.n"]);
    let named = [("top.clk", 0), ("top.bus[7:0]", 1), ("top.cpu.clk", 0)].map(|(name, signal)| (name.to_owned(), signal));
    assert_eq!(names(&whole), named);
    let told = |steps: &[(i64, &str)]| steps.iter().map(|(at, letters)| (*at, (*letters).to_owned())).collect::<Vec<_>>();
    assert_eq!(steps(&whole, "top.clk"), told(&[(0, "0"), (5, "1"), (12, "0")]));
    assert_eq!(steps(&whole, "top.bus[7:0]"), told(&[(0, "XXXXXXXX"), (12, "XXXXXXX-")]));
    assert_eq!(numbers(&whole, "top.n"), [(0, -70.0)]);
    let scopes: Vec<_> = bank(&whole).scopes.iter().map(|scope| (scope.kind.as_str(), scope.name.as_str())).collect();
    assert_eq!(scopes, [("design", "top"), ("instance", "cpu")]);
    assert!(bank(&whole).signals.iter().all(|signal| signal.type_name == "signal"));
    assert_eq!((notes(&whole), left_out(&whole)), (vec![], vec![]));
}

#[test]
fn an_array_of_vectors_is_a_signal_for_each() {
    let whole = read(&memory());
    assert_eq!(labels(&whole), ["m(0)[7:0]", "m(1)[7:0]"]);
    // both changes of the instant make one value
    assert_eq!(levels(&whole, "m(1)[7:0]"), spans(&[((5, 0), "11111110")]));
    assert_eq!(notes(&whole), ["second[7:0] is the same signal as m(1)[7:0]."]);
}

#[test]
fn a_picked_scope_is_taken_in_alone_and_the_list_has_all() {
    let whole = read_as(GHW, &all(Order::Little), &["top.cpu.g(3)"]).expect("it reads");
    // it changes at whole nanoseconds alone, other than the rest of the file
    assert_eq!(labels(&whole), ["run.ghw"]);
    assert_eq!(names(&whole), [("top.cpu.g(3).b".to_owned(), 0)]);
    assert_eq!(steps(&whole, "top.cpu.g(3).b"), [(0, "U".to_owned()), (3, "1".to_owned())]);
    let rows = [("top".to_owned(), 10), ("top.cpu".to_owned(), 8), ("top.cpu.g(3)".to_owned(), 1)];
    assert_eq!(scopes(&whole).0, rows);
}

/// A file with one bit `s` that has the value 0 at `time`.
fn one(time: i64) -> File {
    let mut file = with_types(Order::Little);
    file.signal("s", 1, [1]);
    file.all_at(time, &[LOW]);
    file
}

#[test]
fn a_simulation_too_long_for_its_femtoseconds_is_refused_with_the_limit() {
    let mut file = one(1);
    // the longest time of a file, which a later one is past
    file.changes(i64::MAX, &[(0, &[(1, &[HIGH])]), (1, &[(1, &[LOW])])]);
    let error = read_as(GHW, &file.finish(), &[]).expect_err("2 h 34 min have passed");
    let error = format!("{error:?}");
    assert!(error.contains("steps of 1 fs") && error.contains("2 h 34 min"), "{error}");
    let mut file = one(0);
    file.changes(9_000_000_000_000_000_000, &[(0, &[(1, &[HIGH])])]);
    assert_eq!(steps(&read(&file.finish()), "s"), [(0, "0".to_owned()), (9_000_000_000_000, "1".to_owned())]);
}

#[test]
fn what_is_damaged_in_the_midst_is_told_and_all_before_is_read() {
    let mut file = one(0);
    // there is no second number
    file.changes(2 * NANO, &[(0, &[(1, &[HIGH])]), (NANO, &[(2, &[LOW])])]);
    let whole = read(&file.finish());
    assert_eq!(steps(&whole, "s"), [(0, "0".to_owned()), (2, "1".to_owned())]);
    assert_eq!(known(&whole), [(0, 3)]);
    assert!(left_out(&whole).iter().any(|text| text.contains("damaged in the midst")), "{:?}", left_out(&whole));
}

#[test]
fn a_number_that_a_real_number_cannot_hold_is_told() {
    let mut file = with_types(Order::Little);
    file.signal("n", 2, [1]);
    file.all_at(0, &signed(i64::MAX - 1));
    let whole = read(&file.finish());
    assert!(notes(&whole).iter().any(|text| text.contains("nearest real number") && text.ends_with(": 1.")));
}

#[test]
fn what_cannot_be_read_is_refused_with_the_reason() {
    let mut huge = with_types(Order::Little);
    let bits = huge.ty(PART_ARRAY, &[&[3, WHOLE, 0][..], &signed(1 << 40)].concat());
    huge.signal("s", bits, [1]);
    let mut open = with_types(Order::Little);
    let vectors = open.ty(ARRAY, &[3, 1, 2]);
    open.signal("s", vectors, [1]);
    let mut odd = with_types(Order::Little);
    odd.ty(24, &[]);
    for (file, why) in [
        (huge.finish(), "too many bits"),
        (open.finish(), "damaged"),
        (odd.finish(), "a type of the kind 24"),
        (with_types(Order::Little).finish(), "defines no signals"),
        (b"GHDLwave\n\x10".to_vec(), "ends before its definitions do"),
    ] {
        let error = read_as(GHW, &file, &[]).expect_err("it has nothing to show");
        assert!(format!("{error:?}").contains(why), "{error:?} says {why}");
    }
}
