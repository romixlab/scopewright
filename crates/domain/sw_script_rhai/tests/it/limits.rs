//! A script is untrusted input: each limit ends it, and none of them panics.

use crate::{run, run_within};
use std::sync::Arc;
use sw_script::FakeSamples;
use sw_script::{FakeHost, FaultKind, Go, Language, Limits, Samples, Steps, Value};
use sw_script_api::{ScriptUse, Severity};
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
    assert_eq!(ends("let list = [1]; loop { list += list; }"), FaultKind::Limit, "a list");
    assert_eq!(ends("let list = [1]; loop { list.push(list); }"), FaultKind::Limit, "a list in a list");
    // a text that grows like this ends at the memory of its process alone: see the tests of sw_worker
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
fn a_cleanup_that_fails_after_a_stop_says_so() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(10_000));
    let fault = run(r#"on_end(|| { throw "latched"; }); loop { }"#, &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "the first error is the run's");
    let lines = host.lines();
    assert!(lines.iter().any(|line| line.contains("`on_end` failed") && line.contains("latched")), "{lines:?}");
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
fn mapping_to_a_shared_value_does_not_panic() {
    let host = Arc::new(FakeHost::default());
    let text = "print([1].map(|v| session)); print(#{ a: 1 }.map(|k, v| session)); print([1].zip([2], |a, b| session));";
    run(text, &host).expect("it runs");
    assert_eq!(host.lines(), ["[session]", "#{\"a\": session}", "[session]"]);
}

#[test]
fn a_loop_that_prints_ends_at_its_steps() {
    assert_eq!(ends("loop { print(\"again\"); }"), FaultKind::Limit);
}

/// Whether `text` is refused before it runs, the same way by the check, a run and a decoder.
#[track_caller]
fn is_refused(text: &str) -> bool {
    let table = sw_script::fake_table();
    let checked = Rhai.check(text, ScriptUse::Program, &table);
    let says_so = |message: &str| message.contains("too many constants, names or cases");
    let of_check = checked.findings.iter().any(|found| found.severity == Severity::Error && says_so(&found.message));
    let of_run = run(text, &Arc::new(FakeHost::default())).is_err_and(|fault| fault.kind == FaultKind::Limit && says_so(&fault.message));
    let decoder = format!("{text}\nfn feed(chunk, out) {{ }}");
    let made = Rhai.decoder("wide", &decoder, &Limits::default(), Arc::new(|| Go::On));
    let of_decoder = made.is_err_and(|fault| fault.kind == FaultKind::Limit && says_so(&fault.message));
    assert_eq!((of_check, of_check), (of_run, of_decoder), "one rule for all");
    of_check
}

#[test]
fn a_text_that_takes_long_to_compile_is_refused() {
    let constants: String = (0..8_000).map(|number| format!("{number};")).collect();
    assert!(is_refused(&constants), "each is compared with all before it");
    let names: String = (0..5_000).map(|number| format!("x.a{number};")).collect();
    assert!(is_refused(&names), "so is each name of a property");
    let cases: String = (0..6_000).map(|number| format!("{number}=>1,")).collect();
    assert!(is_refused(&format!("switch 1 {{ {cases} _ => 2 }}")), "so is each value of a switch");
}

#[test]
fn a_text_whose_cases_multiply_is_refused() {
    // eight values lead to each body, which holds the next switch
    let nested = (0..14).fold("1".to_owned(), |body, _| format!("switch 1 {{ 1|2|3|4|5|6|7|8 => {body}, _ => 2 }}"));
    assert!(is_refused(&nested));
}

#[test]
fn a_long_table_in_a_text_runs() {
    let entries: String = (0..1_500).map(|number| format!("t.push({});\n", number * 7)).collect();
    assert!(!is_refused(&format!("let t = [];\n{entries}")));
}
