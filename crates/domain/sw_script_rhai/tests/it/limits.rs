//! A script is untrusted input: each limit ends it, and none of them panics.

use crate::{run, run_within};
use std::sync::Arc;
use sw_script::FakeSamples;
use sw_script::{FakeHost, FaultKind, Go, Language, Limits, Samples, Steps, Value};
use sw_script_rhai::Rhai;
use ww_si::Count;

/// Limits a test passes in no time.
fn tight() -> Limits {
    Limits {
        steps_max: Steps::new(200_000),
        text_max: Count::new(10_000),
        list_max: Count::new(1_000),
        map_max: Count::new(100),
        ..Limits::default()
    }
}

/// Runs `test` on a stack as large as a run's own thread has.
fn deep(test: impl FnOnce() + Send + 'static) {
    let thread = std::thread::Builder::new().stack_size(256 * 1024 * 1024).spawn(test);
    thread.expect("a thread starts").join().expect("the test passes");
}

/// Limits with 10 MB for all variables.
fn small() -> Limits {
    Limits { memory_max: Count::new(10_000_000), ..Limits::default() }
}

/// How `text` ends within [tight].
#[track_caller]
fn ends(text: &str) -> FaultKind {
    let host = Arc::new(FakeHost::default());
    let fault = run_within(text, &host, &tight()).expect_err("a limit ends it");
    assert!(!fault.message.is_empty(), "it says why: {fault:?}");
    fault.kind
}

#[test]
fn an_endless_loop_ends_at_its_steps() {
    assert_eq!(ends("loop { }"), FaultKind::Limit);
    assert_eq!(ends("fn f() { while true { } } f();"), FaultKind::Limit);
}

/// A million calls of a closure in one statement, each made by a native function.
const NESTED_CALLS: &str = "let a = []; a.pad(1_000, 1); let b = a; a.map(|x| b.map(|y| 1).len());";

#[test]
fn calls_made_by_a_native_function_count_as_steps() {
    assert_eq!(ends(NESTED_CALLS), FaultKind::Limit);
}

#[test]
fn a_stop_reaches_the_calls_a_native_function_makes() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(10_000));
    assert_eq!(run(NESTED_CALLS, &host).expect_err("it is stopped").kind, FaultKind::Stopped);
}

#[test]
fn a_stop_is_seen_within_a_few_steps() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(100));
    // few steps, but each could be a call over a large text
    let fault = run("let last = 0; for i in 0..300 { last = i; }", &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped);
}

#[test]
fn a_loop_cannot_catch_its_end() {
    assert_eq!(ends("loop { try { loop { } } catch { } }"), FaultKind::Limit);
}

#[test]
fn a_growing_value_ends_at_its_size() {
    assert_eq!(ends(r#"let text = "0123456789"; loop { text += text; }"#), FaultKind::Limit, "a text");
    assert_eq!(ends("let list = [1]; loop { list += list; }"), FaultKind::Limit, "a list");
    assert_eq!(ends("let list = [1]; loop { list.push(list); }"), FaultKind::Limit, "a list in a list");
    assert_eq!(ends("let bytes = blob(8); loop { bytes += bytes; }"), FaultKind::Limit, "bytes");
    assert_eq!(
        ends("let map = #{}; let i = 0; loop { map[i.to_string()] = i; i += 1; }"),
        FaultKind::Limit,
        "a map"
    );
}

#[test]
fn a_big_value_made_at_once_is_refused() {
    let host = Arc::new(FakeHost::default());
    for text in [
        "blob(1000000000)",
        "let text = \"a\"; text.pad(1000000000, \"b\");",
        "let list = []; list.pad(1000000000, 0);",
    ] {
        let fault = run_within(text, &host, &tight()).expect_err(text);
        assert_eq!(fault.kind, FaultKind::Limit, "{text}: {fault:?}");
    }
}

#[test]
fn a_function_that_calls_itself_ends_at_its_depth() {
    assert_eq!(ends("fn f(n) { f(n + 1) } f(0);"), FaultKind::Limit);
    assert_eq!(ends("fn f(n) { g(n) } fn g(n) { f(n) } f(0);"), FaultKind::Limit);
}

#[test]
fn a_deep_text_is_refused_before_it_runs() {
    let host = Arc::new(FakeHost::default());
    let text = format!("let x = {}1{};", "(".repeat(10_000), ")".repeat(10_000));
    let fault = run(&text, &host).expect_err("it is nested too deep");
    assert!(fault.at.is_some(), "{fault:?}");
}

#[test]
fn a_stop_ends_a_loop_and_its_cleanup_runs() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(10_000));
    let fault = run(r#"on_end(|| print("off")); loop { try { loop { } } catch { } }"#, &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped);
    assert_eq!(host.lines(), ["off"]);
}

#[test]
fn a_cleanup_that_does_not_end_ends_at_its_steps() {
    assert_eq!(ends("on_end(|| { loop { } });"), FaultKind::Limit);
}

#[test]
fn a_command_starts_the_steps_over() {
    let host = Arc::new(FakeHost::default());
    let text = "for round in 0..10 { for i in 0..20_000 { } sleep(q(\"1 ms\")); }";
    run_within(text, &host, &tight()).expect("each round is within the steps");
}

#[test]
fn there_is_no_way_out_of_the_script() {
    let host = Arc::new(FakeHost::default());
    for text in [
        r#"eval("1")"#,
        r#"import "std" as s;"#,
        r#"open_file("/etc/passwd")"#,
        "sleep(1)",
        r#""1".eval()"#,
        r#"Fn("eval").call("1")"#,
        r#"Fn("print").curry("1")"#,
    ] {
        run(text, &host).expect_err(text);
    }
}

#[test]
fn an_analysis_ends_at_its_steps_and_when_stopped() {
    let samples: Arc<dyn Samples> = Arc::new(FakeSamples::default());
    let text = "fn analyse(input, settings) { loop { } }";
    let run = |go| Rhai.analyse(text, &samples, &Value::Unit, &tight(), Arc::new(move || go)).expect_err("it ends");
    assert_eq!(run(Go::On).kind, FaultKind::Limit);
    assert_eq!(run(Go::End).kind, FaultKind::Stopped);
}

#[test]
fn a_value_that_holds_itself_is_told_and_compared() {
    let host = Arc::new(FakeHost::default());
    let text = "
        let list = [1]; list.push(list); print(list); print(list == list);
        let f = 0; f = || f; print(f); print([f]); print(#{ f: f });
    ";
    run(text, &host).expect("it runs");
    let lines = host.lines();
    assert_eq!(lines[..2], ["[1, [1]]", "true"], "a list takes a copy of itself");
    let starts = ["Fn(", "[Fn(", "#{\"f\": Fn("];
    for (line, start) in lines[2..].iter().zip(starts) {
        assert!(
            line.starts_with(start) && line.len() < 100,
            "a function that captured itself is told by its name: {line}"
        );
    }
    assert_eq!(lines.len(), 5, "each is told once: {lines:?}");
}

#[test]
fn a_list_10_000_deep_is_told_to_a_depth_and_not_compared() {
    deep(|| {
        let host = Arc::new(FakeHost::default());
        let text = "let list = []; for i in 0..10_000 { list = [list]; } print(list); list == list";
        let fault = run(text, &host).expect_err("it is too deep to compare");
        assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
        assert!(host.lines()[0].contains("[…]"), "it is told to a depth: {:?}", host.lines());
    });
}

#[test]
fn a_list_too_deep_for_a_command_is_refused() {
    let host = Arc::new(FakeHost::default());
    let text = "let list = []; for i in 0..100 { list = [list]; } session.new(list);";
    let fault = run(text, &host).expect_err("no command takes it");
    assert!(fault.message.contains("nested"), "it says why: {fault:?}");
    assert!(host.calls().is_empty(), "nothing was sent");
}

#[test]
fn a_path_longer_than_any_command_is_refused() {
    let host = Arc::new(FakeHost::default());
    let fault = run("let n = \"a\"; n.pad(1_000, \"a\"); session[n]", &host).expect_err("it is too long");
    assert!(fault.message.contains("a path has at most"), "{fault:?}");
    let fault = run("let n = session; loop { n = n[1_000_000]; }", &host).expect_err("it names nothing");
    assert!(fault.message.contains("`session[1000000]` names no command"), "it ends at the first: {fault:?}");
}

#[test]
fn commands_kept_in_a_list_count_with_their_paths() {
    let host = Arc::new(FakeHost::default());
    let text = "
        let all = []; all.pad(99_000, session.history); for i in 0..3 { print(i); }
    ";
    let fault = run_within(text, &host, &small()).expect_err("the commands are too large");
    assert!(fault.message.contains("together"), "it is the memory: {fault:?}");
}

#[test]
fn mapping_to_a_shared_value_does_not_panic() {
    let host = Arc::new(FakeHost::default());
    let text = "print([1].map(|v| session)); print(#{ a: 1 }.map(|k, v| session)); print([1].zip([2], |a, b| session));";
    run(text, &host).expect("it runs");
    assert_eq!(host.lines(), ["[session]", "#{\"a\": session}", "[session]"]);
}

#[test]
fn many_large_lists_end_at_the_memory_of_all_and_the_cleanup_runs() {
    let host = Arc::new(FakeHost::default());
    let copies: String = (0..200).map(|nth| format!("let v{nth} = big; ")).collect();
    let text = format!("on_end(|| print(\"off\")); let big = []; big.pad(90_000, 1); {copies}");
    let fault = run_within(&text, &host, &small()).expect_err("together they are too large");
    assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
    assert!(fault.message.contains("together"), "it is the memory: {fault:?}");
    assert_eq!(host.lines(), ["off"], "the cleanup runs");
}

#[test]
fn a_few_large_lists_are_within_the_memory() {
    let host = Arc::new(FakeHost::default());
    let copies: String = (0..20).map(|nth| format!("let v{nth} = big; ")).collect();
    let text = format!("let big = []; big.pad(90_000, 1); {copies} for i in 0..100 {{ let small = i; }}");
    run(&text, &host).expect("they fit");
}

#[test]
fn lists_held_by_functions_that_call_each_other_count_together() {
    let host = Arc::new(FakeHost::default());
    let text = "fn hold(n) { let big = []; big.pad(90_000, 1); if n > 0 { hold(n - 1); } big.len() } hold(20);";
    let fault = run_within(text, &host, &small()).expect_err("together they are too large");
    assert!(fault.message.contains("together"), "it is the memory: {fault:?}");
    run(text, &host).expect("they fit in the memory a run has");
}

#[test]
fn a_chain_of_functions_ends_at_its_depth() {
    deep(|| {
        let host = Arc::new(FakeHost::default());
        let fault = run("let f = || 0; loop { let g = f; f = || g; }", &host).expect_err("it grows without an end");
        assert_eq!(fault.kind, FaultKind::Limit, "{fault:?}");
        assert!(fault.message.contains("nested"), "it is the depth: {fault:?}");
    });
}

#[test]
fn a_loop_that_prints_ends_at_its_steps() {
    assert_eq!(ends("loop { print(\"again\"); }"), FaultKind::Limit);
}

#[test]
fn the_memory_watch_does_not_move_the_places() {
    let place = |text: &str| {
        let host = Arc::new(FakeHost::default());
        run(text, &host).expect("it runs");
        host.place().expect("it called a command")
    };
    let straight = place("     { session.history.undo();       }");
    assert_eq!(place("loop { session.history.undo(); break; }"), straight, "of a command");

    let failed = |text: &str| run(text, &Arc::new(FakeHost::default())).expect_err("it throws").at.expect("it has a place");
    assert_eq!(failed("loop { throw 1; }"), failed("     { throw 1; }"), "of an error");
}
