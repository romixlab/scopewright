//! Files by the reader as a module of the app has it.

use crate::corpus::ALL;
use crate::fst_files::{self, CHANGES_SIGNED, NAMES_LZ4, Pack};
use crate::ghw_files::{self, Order};
use crate::recorded::{
    bank, fine_numbers, known, labels, left_out, levels, module, names, notes, numbers, read, scopes, starts, steps, texts,
};
use eventfull_table_host::FeedLink;
use eventfull_table_testkit::{Sample, check_recordings};
use sw_waves::vcd::SIGNALS_MAX;
use sw_waves::{FST, GHW, VCD};
use ww_tape::bank::SignalLevels;

/// A nanosecond in femtoseconds.
const NANO: i64 = 1_000_000;

/// A file with one signal `s` in the scope `top`, defined by `kind` and counted in nanoseconds, with these `changes`.
fn one(kind: &str, changes: &str) -> Vec<u8> {
    let text = format!("$timescale 1ns $end $scope module top $end $var {kind} ! s $end $upscope $end $enddefinitions $end\n{changes}\n");
    text.into_bytes()
}

#[test]
fn every_kind_of_signal_stands_at_its_exact_time() {
    let whole = read(ALL.as_bytes(), &[]).expect("it reads");
    assert_eq!(labels(&whole), ["top.clk", "top.bus[8:0]", "top.cpu.u", "top.cpu.state", "top.cpu.go"]);
    // a step is 100 fs, so 10005 steps are 1 ns and 500 fs
    let first = NANO + 500;
    assert_eq!(
        levels(&whole, "top.clk"),
        [
            ((0, NANO), "0".to_owned()),
            ((first, 2 * NANO), "1".to_owned()),
            // the glitch at 2 ns has no length and is kept
            ((2 * NANO, 2 * NANO), "0".to_owned()),
            ((2 * NANO, 3 * NANO), "1".to_owned()),
        ]
    );
    assert_eq!(
        levels(&whole, "top.bus[8:0]"),
        [((0, NANO), "XXXXXXXXX".to_owned()), ((first, 3 * NANO), "01ZXLHWU-".to_owned())]
    );
    assert_eq!(fine_numbers(&whole, "top.cpu.u"), [(0, 1.5), (2 * NANO, -2000.0)]);
    assert_eq!(texts(&whole, "top.cpu.state"), [(0, Some("IDLE".to_owned())), (2 * NANO, Some("RUN".to_owned()))]);
    assert_eq!(texts(&whole, "top.cpu.go"), [(first, None)]);
    assert_eq!(notes(&whole), ["top.cpu.clk is the same signal as top.clk."]);
    assert_eq!(left_out(&whole), [""; 0]);
}

#[test]
fn numbers_of_a_file_of_whole_nanoseconds_are_a_curve() {
    let whole = read(&one("real 64", "#0 r0.5 ! #7 r1e3 ! #9 rinf ! "), &[]).expect("it reads");
    assert_eq!(numbers(&whole, "top.s"), [(0, 0.5), (7, 1000.0)]);
    assert_eq!(left_out(&whole), ["Real numbers that are infinite or no number: 1."]);
}

#[test]
fn a_value_that_is_said_again_is_no_change() {
    let whole = read(&one("wire 1", "#0 1! #5 1! #8 0! #9"), &[]).expect("it reads");
    assert_eq!(steps(&whole, "top.s"), [(0, "1".to_owned()), (8, "0".to_owned())]);
}

#[test]
fn a_value_that_is_too_long_makes_no_change_of_its_code() {
    // the code of the long value reads like a change of the clock
    let head = "$timescale 1ns $end $scope module top $end $var wire 1 ! clk $end $var wire 8 1! bus $end $upscope $end";
    let text = format!("{head} $enddefinitions $end\n#0 0! #5 b{} 1! #9\n", "1".repeat(90_000));
    let whole = read(text.as_bytes(), &[]).expect("it reads");
    assert_eq!(steps(&whole, "top.clk"), [(0, "0".to_owned())]);
}

#[test]
fn a_cut_file_gives_its_good_part_and_says_so() {
    // #30 may have been #300, and it is not taken for a time
    let text = String::from_utf8(one("wire 1", "#0 1! #20 0! #30")).expect("text");
    let whole = read(text.trim_end().as_bytes(), &[]).expect("it reads");
    assert_eq!(steps(&whole, "top.s"), [(0, "1".to_owned()), (20, "0".to_owned())]);
    let left = left_out(&whole);
    assert!(left.iter().any(|text| text.contains("as if it were cut")), "{left:?}");
}

#[test]
fn a_file_without_its_definitions_is_refused_with_the_reason() {
    for (file, why) in [
        ("$scope module top $end $var wire 1 ! s $end", "ends before its definitions do"),
        ("$enddefinitions $end #0", "defines no signals"),
        ("$timescale 1 day $end $enddefinitions $end", "no unit of time"),
        ("$var wire 70000 ! s $end $enddefinitions $end", "at most 65535"),
        ("$timescale 1 ps $end $var wire 5000 ! s $end $enddefinitions $end", "at most 4096"),
    ] {
        let error = read(file.as_bytes(), &[]).expect_err("it has nothing to show");
        assert!(format!("{error:?}").contains(why), "{error:?} says {why}");
    }
}

#[test]
fn times_that_do_not_fit_and_that_go_back_are_told() {
    let whole = read(&one("wire 1", "#9 1! #4 0! #9223372036854775808 1!"), &[]).expect("it reads");
    assert_eq!(steps(&whole, "top.s"), [(9, "1".to_owned()), (9, "0".to_owned())], "both are kept, at one time");
    assert!(left_out(&whole).iter().any(|text| text.contains("past the end of the timeline")));
    assert!(notes(&whole).iter().any(|text| text.contains("Times that go back") && text.ends_with(": 1.")));
}

#[test]
fn a_simulation_too_long_for_its_femtoseconds_is_refused_with_the_limit() {
    let file = |changes: &str| format!("$timescale 1 fs $end $var wire 1 ! s $end $enddefinitions $end\n{changes}\n");
    let error = read(file("#1 1! #9223372036854775808 0!").as_bytes(), &[]).expect_err("2 h 34 min have passed");
    let error = format!("{error:?}");
    assert!(error.contains("steps of 1 fs") && error.contains("2 h 34 min"), "{error}");
    // whole picoseconds have room, though the file counts in femtoseconds
    let whole = read(file("#1000 1! #9223372036854776000 0!").as_bytes(), &[]).expect("it reads");
    let after = 9_223_372_036_854_776_000_u64;
    let nanos = i64::try_from(after / 1_000_000).expect("it fits");
    assert_eq!(starts(&whole, "s"), [(0, "1".to_owned()), (nanos, "0".to_owned())]);
    assert_eq!(left_out(&whole), [""; 0]);
}

#[test]
fn a_picked_scope_is_taken_in_alone_and_the_list_has_all() {
    let whole = read(ALL.as_bytes(), &["top.cpu"]).expect("it reads");
    // the clock has its name in the picked scope
    assert_eq!(labels(&whole), ["top.cpu.clk", "top.cpu.u", "top.cpu.state", "top.cpu.go"]);
    let (rows, listed) = scopes(&whole);
    assert_eq!(rows, [("top".to_owned(), 6), ("top.cpu".to_owned(), 4)]);
    assert_eq!((listed.signals.get(), listed.is_folded), (6, false));
    let error = read(ALL.as_bytes(), &["top.gpu"]).expect_err("there is no such scope");
    assert!(format!("{error:?}").contains("none of the scopes"), "{error:?}");
}

/// A file with `scopes` scopes of 1,000 signals each, that counts its times in `step`.
fn thousands(step: &str, scopes: u32) -> String {
    let mut text = format!("$timescale {step} $end\n");
    for scope in 0..scopes {
        text.push_str(&format!("$scope module m{scope} $end\n"));
        (0..1_000).for_each(|signal| text.push_str(&format!("$var wire 1 {scope}_{signal} s{signal} $end\n")));
        text.push_str("$upscope $end\n");
    }
    text.push_str("$enddefinitions $end\n#0\n14_999\n10_0\n#5\n");
    text
}

#[test]
fn a_file_of_thousands_of_signals_is_one_bank_with_all_of_them() {
    let whole = read(thousands("1 ns", 20).as_bytes(), &[]).expect("it reads");
    assert_eq!(labels(&whole), ["run.vcd"]);
    assert_eq!(bank(&whole).signals.len(), 20_000);
    assert_eq!(steps(&whole, "m0.s0"), [(0, "1".to_owned())]);
    assert_eq!(steps(&whole, "m4.s999"), [(0, "1".to_owned())]);
    assert!(steps(&whole, "m19.s999").is_empty(), "it never is known");
    assert_eq!(left_out(&whole), [""; 0]);
    let (rows, listed) = scopes(&whole);
    assert_eq!(rows.len(), 20);
    assert!(u64::from(listed.signals_max.get()) > listed.signals.get());
}

#[test]
fn a_file_of_thousands_of_signals_in_picoseconds_gives_the_first_and_tells_of_the_others() {
    let text = thousands("1 ps", 5);
    let whole = read(text.as_bytes(), &[]).expect("it reads");
    assert_eq!(labels(&whole).len(), SIGNALS_MAX);
    assert_eq!(levels(&whole, "m0.s0"), [((0, 0), "1".to_owned())]);
    let left = left_out(&whole);
    assert!(left.iter().any(|text| text.starts_with("4000 signals are left out")), "{left:?}");
    let (rows, listed) = scopes(&whole);
    assert_eq!((rows.len(), listed.signals_max.get() as usize), (5, SIGNALS_MAX));
    let last = read(text.as_bytes(), &["m4"]).expect("it reads");
    assert_eq!(levels(&last, "m4.s999"), [((0, 0), "1".to_owned())]);
    assert_eq!(left_out(&last), [""; 0]);
}

#[test]
fn a_file_of_whole_nanoseconds_is_a_bank_beside_its_numbers_texts_and_events() {
    let text = ALL.replace("100 fs", "10 ns");
    let whole = read(text.as_bytes(), &[]).expect("it reads");
    assert_eq!(labels(&whole), ["run.vcd", "top.cpu.u", "top.cpu.state", "top.cpu.go"]);
    let named = [("top.clk", 0), ("top.bus[8:0]", 1), ("top.cpu.clk", 0)].map(|(name, signal)| (name.to_owned(), signal));
    assert_eq!(names(&whole), named, "a signal has all its names");
    assert_eq!(notes(&whole), [""; 0], "so nothing is to be told of the second one");
    let def = bank(&whole);
    let signals: Vec<_> = def.signals.iter().map(|signal| (signal.width.0, signal.type_name.as_str())).collect();
    assert_eq!(signals, [(1, "wire"), (9, "reg")]);
    assert!(def.signals.iter().all(|signal| signal.levels == SignalLevels::Nine));
    let scopes: Vec<_> = def.scopes.iter().map(|scope| (scope.parent.0, scope.kind.as_str(), scope.name.as_str())).collect();
    assert_eq!(scopes, [(0, "module", "top"), (1, "module", "cpu")]);
    let told = |steps: &[(i64, &str)]| steps.iter().map(|(at, letters)| (*at, (*letters).to_owned())).collect::<Vec<_>>();
    // the glitch at 200 us has no length and is kept
    let clock = told(&[(0, "0"), (100_050, "1"), (200_000, "0"), (200_000, "1")]);
    assert_eq!(steps(&whole, "top.clk"), clock);
    assert_eq!(steps(&whole, "top.cpu.clk"), clock);
    assert_eq!(steps(&whole, "top.bus[8:0]"), told(&[(0, "XXXXXXXXX"), (100_050, "01ZXLHWU-")]));
    assert_eq!(numbers(&whole, "top.cpu.u"), [(0, 1.5), (200_000, -2000.0)]);
    assert_eq!(texts(&whole, "top.cpu.go"), [(100_050 * NANO, None)]);
}

#[test]
fn a_bank_reaches_to_the_end_of_its_file() {
    let whole = read(&one("wire 1", "#3 1! #500"), &[]).expect("it reads");
    assert_eq!(known(&whole), [(3, 500)]);
}

#[test]
fn a_signal_of_thousands_of_bits_is_read_whole() {
    let digits = "10".repeat(5_000);
    let whole = read(&one("reg 10000", &format!("#1 b{digits} ! #2")), &[]).expect("it reads");
    assert_eq!(steps(&whole, "top.s"), [(1, digits)]);
    assert_eq!(left_out(&whole), [""; 0]);
}

#[test]
fn signals_past_the_wires_of_a_bank_go_on_in_the_next_one() {
    let mut text = "$timescale 1 ns $end $scope module top $end\n".to_owned();
    (0..257).for_each(|signal| text.push_str(&format!("$var reg 65535 c{signal} s{signal} $end\n")));
    text.push_str("$upscope $end $enddefinitions $end\n#0 b1 c0 #7 b10 c256 #9\n");
    let whole = read(text.as_bytes(), &[]).expect("it reads");
    assert_eq!(labels(&whole), ["run.vcd", "run.vcd (2)"]);
    assert_eq!(names(&whole), [("top.s256".to_owned(), 0)], "the last one is alone in the second bank");
    let told = steps(&whole, "top.s256");
    assert!(matches!(told.as_slice(), [(7, letters)] if letters.ends_with("0010")), "{} changes", told.len());
    assert_eq!((notes(&whole), left_out(&whole)), (vec![], vec![]));
}

#[test]
fn the_readers_keep_the_contract() {
    let module = module();
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    let whole = ALL.replace("100 fs", "10 ns");
    let fst = fst_files::all((CHANGES_SIGNED, Pack::Lz4), NAMES_LZ4, false);
    let ghw = ghw_files::all(Order::Little);
    let whole_ghw = ghw_files::whole();
    let sample = |reader, name, bytes| Sample { reader, name, bytes };
    let files = [
        sample(VCD, "all.vcd", ALL.as_bytes()),
        sample(VCD, "whole.vcd", whole.as_bytes()),
        sample(FST, "all.fst", &fst),
        sample(GHW, "all.ghw", &ghw),
        sample(GHW, "whole.ghw", &whole_ghw),
    ];
    check_recordings(&module, link, &files, &[]);
}
