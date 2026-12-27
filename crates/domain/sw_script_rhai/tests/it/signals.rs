//! The functions that make data in blocks as a script calls them (SCR-13): their forms, their errors and their limits, and an
//! agent's script that writes such blocks.

use crate::gate::{Bench, agent, person};
use crate::{printed, run, run_within};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_capture_api::{Capture as _, TrackFilterOwned};
use sw_script::{FakeHost, Fault, FaultKind, Limits, Steps};
use sw_script_api::ScriptRunStateOwned;
use ww_api::prelude::MaxLen;

/// The one line that `print` of `value` gives after `before`.
#[track_caller]
fn shown(before: &str, value: &str) -> String {
    printed(&format!("{before} print({value});")).join("\n")
}

/// The error that ends `text`.
#[track_caller]
fn fault(text: &str) -> Fault {
    run(text, &Arc::new(FakeHost::default())).expect_err(text)
}

#[test]
fn what_is_random_is_the_same_at_every_run_and_goes_on() {
    let of = |seed: u32| shown(&format!("let r = random({seed});"), "r.next(4)");
    assert_eq!(of(7), of(7));
    assert_ne!(of(7), of(8), "another seed");
    let whole = "let a = random(7); let b = random(7); let one = b.next(1); one += b.next(3);";
    assert_eq!(shown(whole, "a.next(4) == one"), "true", "in blocks of any length");
    assert_eq!(shown("let r = random(1);", "r.next(50).all(|n| n >= 0.0 && n < 1.0)"), "true");
}

#[test]
fn a_noise_is_silent_where_it_is_asked_to_be() {
    let hiss = "let hiss = noise(3, 64, 16); let quiet = []; quiet.pad(32, 0.0); let loud = []; loud.pad(32, 1.0);";
    assert_eq!(shown(hiss, "hiss.next(quiet).len()"), "16", "a hop a call");
    assert_eq!(shown(hiss, "hiss.next(quiet).all(|n| n == 0.0)"), "true");
    assert_eq!(shown(hiss, "hiss.next(loud).some(|n| n != 0.0)"), "true");
}

#[test]
fn a_noise_is_as_loud_as_a_column_of_a_picture() {
    let made = "let p = fill_outline([[0, 0, 2, 0, 2, 1, 0, 1], [3, 0, 4, 0, 4, 2, 3, 2]], 4, 2); let a = noise(3, 64, 16); let b = noise(3, 64, 16);";
    let told = "let loud = []; loud.pad(32, 0.25); loud[10] = 0.75;";
    assert_eq!(shown(&format!("{made} {told}"), "a.next_column(p, 0, 10, 0.5, 0.25) == b.next(loud)"), "true");
}

#[test]
fn an_outline_covers_its_cells_with_the_top_row_first() {
    // the lower half of a box, beside a dot that spans the whole height
    let rings = "let p = fill_outline([[0, 0, 2, 0, 2, 1, 0, 1], [3, 0, 4, 0, 4, 2, 3, 2]], 4, 2);";
    for held in ["p.cells(0) == [0.0, 1.0]", "p.cells(2) == [0.0, 0.0]", "p.cells(3) == [1.0, 1.0]"] {
        assert_eq!(shown(rings, held), "true", "{held}");
    }
}

#[test]
fn points_and_steps_lie_evenly() {
    for held in [
        "points_along([0, 0, 4, 0], 4).x == [0.0, 1.0, 2.0, 3.0]",
        "points_along([0, 0, 4, 0], 4).y == [0.0, 0.0, 0.0, 0.0]",
        "nearest_points([0, 0, 5, 0], [9, 0, 6, 0]) == [1, 1]",
        "evenly(now(), q(\"5 ns\"), 3).map(|t| t - now()) == [q(\"0 s\"), q(\"5 ns\"), q(\"10 ns\")]",
        "rows_of(#{ id: [7, 8], data: \"x\" }) == [#{ id: 7, data: \"x\" }, #{ id: 8, data: \"x\" }]",
        "rows_of(#{ id: [] }) == []",
        "straight_between([0, 1, 0], 2) == [0.0, 0.5, 1.0, 0.5, 0.0, 0.0]",
    ] {
        assert_eq!(shown("", held), "true", "{held}");
    }
}

#[test]
fn a_pulse_is_as_wide_as_its_duty_and_a_filter_smooths_it() {
    let duties = "let half = []; half.pad(40, 0.5); let out = pulse_width(4); let levels = out.next(half);";
    assert_eq!(shown(duties, "levels.len()"), "160", "a period for each duty");
    let high = "let high = 0; for level in levels { high += level; }";
    assert_eq!(shown(&format!("{duties} {high}"), "high"), "80", "half of the time");
    let filtered = format!("{duties} let f = low_pass(10.0, 1000.0, 0.5);");
    assert_eq!(shown(&filtered, "f.next(levels, 4, 0).len()"), "40", "each fourth");
}

#[test]
fn an_argument_that_does_not_fit_is_an_error_the_script_may_catch() {
    for text in [
        "noise(1, 63, 16)",
        "pulse_width(0)",
        "rows_of(#{ id: [7, 8], at: [1] })",
        "rows_of(#{ id: 7 })",
        "evenly(now(), q(\"1 s\"), -1)",
        "evenly(now(), q(\"1 V\"), 1)",
        "low_pass(0.0, 1000.0, 0.0)",
        "fill_outline([[0, 0]], 0, 1)",
        "points_along([0, 0, 1], 4)",
        "scaled([\"a\"], 1.0, 0.0)",
    ] {
        assert_eq!(fault(text).kind, FaultKind::Script, "{text}");
        assert_eq!(printed(&format!("try {{ {text}; }} catch {{ print(\"caught\"); }}")), ["caught"], "{text}");
    }
}

#[test]
fn a_block_costs_steps_by_its_length() {
    // the loop alone takes far fewer
    let limits = Limits { steps_max: Steps::new(20_000), ..Limits::default() };
    let host = Arc::new(FakeHost::default());
    run_within("random(1).next(100);", &host, &limits).expect("a short one");
    let fault = run_within("let r = random(1); for n in 0..100 { r.next(10000); }", &host, &limits).expect_err("a million numbers");
    assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
}

/// Tracks of each kind, a block in each.
const BLOCKS: &str = r#"
let start = now();
let made = capture.create_block_tracks(#{ tape: "made", tracks: [
    #{ name: "lines", holds: #{ Levels: #{ start: start, period: q("1 kHz"), channels: 2 } } },
    #{ name: "level", holds: #{ Numbers: #{ start: start, period: q("1 kHz"), channels: 1 } } },
    #{ name: "bus", holds: #{ CanFrames: q("500 kBd") } },
] });
capture.append_levels(made[0], blob(8, 3), ());
capture.append_samples(made[1], random(5).next(8), ());
capture.append_frames(made[2], [#{ at: start, id: 0x123, data: blob(2, 7) }]);
print("made");
sleep(q("1 h"));
"#;

#[test]
fn an_agents_script_writes_blocks_under_the_rights_of_the_agent() {
    let bench = Bench::new();
    let run = bench.start(&agent(), BLOCKS, true).expect("it starts");
    bench.until(|| (!bench.lines(run).is_empty()).then_some(()));
    assert_eq!(bench.lines(run), ["made"], "every block is written, and the script goes on");
    let all = TrackFilterOwned { tape: None, source: None, name: None };
    let tracks = block_on(bench.served.capture().tracks(&person(), all, None, 50)).expect("the tracks").tracks;
    let track = |name: &str| {
        let named = tracks.iter().find(|track| track.name.as_str() == name);
        named.unwrap_or_else(|| panic!("`{name}` is made: {tracks:?}")).track
    };
    let items = |name: &str| {
        block_on(bench.served.capture().summary(&person(), track(name), None))
            .expect("readable")
            .items
            .get()
    };
    // the frames of a bus are listed as those of a recording: the name given stands on the lane
    assert_eq!((items("lines"), items("level"), items("CAN")), (8, 8, 1));
    let more = MaxLen::new(vec![1; 8]).expect("a short block");
    let refused = block_on(bench.served.capture().append_levels(&agent(), track("lines"), more, None)).expect_err("it is the script's");
    assert!(
        format!("{refused:?}").contains("another actor made the track"),
        "the script acts under a name of its own: {refused:?}"
    );
    bench.stop(run);
    assert_eq!(bench.ended(run).state, ScriptRunStateOwned::Stopped);
}
