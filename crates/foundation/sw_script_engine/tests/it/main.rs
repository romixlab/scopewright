//! The engine on its own, as a program without Scopewright's commands uses it: what a script cannot do, and what ends it.

use std::ops::ControlFlow;
use sw_script_engine::rhai::grain::Vm;
use sw_script_engine::rhai::{Dynamic, Scope};
use sw_script_engine::{Fault, FaultKind, Limits, Meter, Place, Steps, compile, engine, fault};
use ww_si::Count;

const LIMITS: Limits = Limits {
    calls_max: Count::new(8),
    text_max: Count::new(1_000),
    list_max: Count::new(100),
    map_max: Count::new(100),
    variables_max: Count::new(16),
    functions_max: Count::new(4),
    nesting_max: Count::new(16),
};

/// What `text` gives, while `look` says to go on.
fn run_while(text: &str, look: fn() -> ControlFlow<()>) -> Result<Dynamic, Fault> {
    let mut engine = engine(&LIMITS, |_| None);
    let meter = Meter::install(&mut engine, Steps::new(10_000), Box::new(move |_| look()));
    let (_, program) = compile(&engine, text)?;
    let given = Vm::new(&engine).eval_with_callbacks(&mut Scope::new(), &program.into_shared());
    given.map_err(|error| fault(error, &meter))
}

fn run(text: &str) -> Result<Dynamic, Fault> {
    run_while(text, || ControlFlow::Continue(()))
}

#[track_caller]
fn ends(text: &str) -> FaultKind {
    run(text).expect_err(text).kind
}

#[test]
fn a_script_gives_its_last_value() {
    let given = run("fn twice(n) { n * 2 } twice(21)").expect("it runs");
    assert_eq!(given.as_int(), Ok(42));
}

#[test]
fn an_endless_script_ends_at_its_steps_and_cannot_catch_that() {
    assert_eq!(ends("loop { }"), FaultKind::Limit);
    assert_eq!(ends("loop { try { loop { } } catch { } }"), FaultKind::Limit);
    assert_eq!(ends("fn f(n) { f(n + 1) } f(0)"), FaultKind::Limit, "calls in calls");
}

#[test]
fn a_value_that_grows_ends_at_its_size() {
    assert_eq!(ends("let text = \"x\"; loop { text += text; }"), FaultKind::Limit, "a text");
    assert_eq!(ends("let list = [1]; loop { list += list; }"), FaultKind::Limit, "a list");
}

#[test]
fn a_script_is_stopped_from_outside() {
    let stopped = run_while("loop { }", || ControlFlow::Break(()));
    assert_eq!(stopped.expect_err("it is stopped").kind, FaultKind::Stopped);
}

#[test]
fn a_script_has_no_way_out() {
    for text in [
        "eval(\"1\")",
        "import \"a\" as b;",
        "sleep(1)",
        "sleep(1.0)",
        "timestamp()",
        "open_file(\"a\")",
    ] {
        assert_eq!(ends(text), FaultKind::Script, "{text}");
    }
}

#[test]
fn an_error_names_its_place() {
    let error = run("let a = 1;\nlet b = a.missing;").expect_err("a number has no such field");
    assert_eq!(error.at.map(|at| at.line), Some(2), "{error}");
    let error = run("let a = ;").expect_err("it does not parse");
    assert_eq!(error.at, Some(Place { line: 1, column: 9 }), "{error}");
    assert!(error.to_string().starts_with("line 1, character 9: "), "{error}");
}
