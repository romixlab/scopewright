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
