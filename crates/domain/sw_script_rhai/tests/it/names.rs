//! Names a script gives to its own variables and functions, where the app has an area or a device of that name.

use crate::checks::{BENCH, on_bench};
use crate::gate::{Bench, person};
use crate::{printed, run};
use std::sync::Arc;
use sw_script::{FakeHost, Language, check, effects};
use sw_script_api::{ScriptRunStateOwned, ScriptUse, Severity};
use sw_script_rhai::Rhai;

const ENABLE: &str = "devices.pw0.supply.enable";

/// Checks that the program `text` may run and that its list is empty: nothing in it is a command.
#[track_caller]
fn reaches_nothing(text: &str) {
    let found = on_bench(text);
    assert!(check::first_error(&found).is_none(), "{text}: {found:?}");
    assert!(found.calls.is_empty(), "{text}: {found:?}");
}

/// Checks that the list of `text` names `path`, or has a call without a name, for which the gate asks.
#[track_caller]
fn is_told(text: &str, path: &str) {
    let found = on_bench(text);
    let is_unnamed = found.calls.iter().any(|call| call.path.is_none() && !call.effects.is_read());
    assert!(effects::risky(&found.calls).contains(path) || is_unnamed, "{text}: {found:?}");
}

#[test]
fn a_name_of_the_script_wins_over_an_area() {
    let texts = [
        ("let", "let session = [1, 2]; session.push(3); print(session.len());", "3"),
        ("const", "const session = 7; print(session);", "7"),
        ("a parameter", "fn twice(session) { session * 2 } print(twice(4));", "8"),
        ("a parameter of a closure", "let f = |session| session + 1; print(f.call(4));", "5"),
        ("a captured variable", "let session = 5; let f = || session + 1; print(f.call());", "6"),
        ("a loop", "let sum = 0; for session in 0..4 { sum += session; } print(sum);", "6"),
        (
            "the count of a loop",
            "let sum = 0; for (x, session) in [5, 5] { sum += session; } print(sum);",
            "1",
        ),
        ("a caught error", "try { throw 9; } catch (session) { print(session); }", "9"),
        ("a function", "fn session(x) { x + 1 } print(session(1));", "2"),
        ("a function as a value", "fn session(x) { x + 1 } print([1].map(session)[0]);", "2"),
        ("a field", "let session = #{ name: 1 }; session.name = 4; print(session.name);", "4"),
        ("a new value", "let session = 1; session = 3; session += 1; print(session);", "4"),
    ];
    for (way, text, line) in texts {
        reaches_nothing(text);
        assert_eq!(printed(text), [line], "{way}");
    }
}

#[test]
fn a_shadowed_name_gives_one_mild_hint() {
    for (text, hint) in [
        ("let session = 1; { let session = 2; }", "area"),
        ("fn f(session) { session } f(1);", "area"),
        ("fn session() { 1 } session();", "area"),
        ("for pw0 in 0..2 { }", "`devices.pw0`"),
    ] {
        let found = on_bench(text);
        let [noted] = found.findings.as_slice() else {
            panic!("{text}: {found:?}")
        };
        assert_eq!(noted.severity, Severity::Warning, "{text}");
        assert!(noted.message.contains(hint) && noted.at.is_some(), "{text}: {noted:?}");
    }
    let found = on_bench("let f = || session.history.undo(); f.call();");
    assert!(found.findings.is_empty(), "a closure that uses the area gives it no other name: {found:?}");
}

#[test]
fn the_area_is_there_outside_the_scope_of_the_name() {
    let enable = "pw0.supply.enable();";
    for text in [
        format!("{{ let pw0 = 1; }} {enable}"),
        format!("{enable} let pw0 = 1;"),
        format!("for pw0 in 0..2 {{ }} {enable}"),
        format!("fn f(pw0) {{ pw0 }} f(1); {enable}"),
        format!("let pw0 = 1; fn f() {{ {enable} }} f();"),
        format!("let f = || {{ {enable} }}; let pw0 = 1; f.call();"),
        format!("let pw0 = 1; devices.{enable}"),
        "let pw0 = pw0; pw0.supply.enable();".to_owned(),
    ] {
        let found = on_bench(&text);
        assert!(effects::risky(&found.calls).contains(ENABLE), "{text}: {found:?}");
        assert!(check::first_error(&found).is_none(), "{text}: {found:?}");
    }
}

/// A name of the script never makes one command look like another one, nor like none.
#[test]
fn a_shadowed_name_hides_no_call() {
    for text in [
        // the other device, or area, under a name of the app
        "let session = pw0; session.supply.enable();",
        "let session = [pw0]; session[0].supply.enable();",
        "fn on(session) { session.supply.enable(); } on(pw0);",
        "for session in [pw0] { session.supply.enable(); }",
        "const session = pw0.supply; session.enable();",
        "let session = pw0; let f = || session.supply.enable(); f.call();",
        "let session = 1; let f = || session.supply.enable(); session = pw0; f.call();",
        "let session = 1; let f = || { session = pw0; }; f.call(); session.supply.enable();",
        "try { throw pw0; } catch (session) { session.supply.enable(); }",
        "let session = #{ start: || pw0.supply.enable() }; session.start();",
        "fn session(d) { d.supply.enable(); } [pw0].map(session);",
        // one closure, written twice: once over the variable, once over the device
        "{ let pw0 = 1; let f = || pw0.supply.enable(); } let g = || pw0.supply.enable(); g.call();",
        "let f = || { let g = || pw0.supply.enable(); g.call(); }; f.call();",
        // the parameter belongs to one of two functions of the name
        "fn int.on(pw0) { pw0 } fn string.on(other) { pw0.supply.enable(); } \"a\".on(1);",
        // the variables of the caller, which may be there or not
        "fn on() { pw0.supply.enable(); } on!(); { let pw0 = 1; }",
        "fn on() { session.supply.enable(); } let session = pw0; on!();",
        // a name of the language is no way around the list
        "let safe = |d| d.supply.enable(); safe.call(pw0);",
        "fn sleep(d) { d.supply.enable(); } sleep(pw0);",
    ] {
        is_told(text, ENABLE);
    }
    let found = on_bench("let pw0 = session; pw0.history.undo();");
    let paths: Vec<_> = found.calls.iter().filter_map(|call| call.path.as_deref()).collect();
    assert_eq!(paths, ["session.history.undo"], "the command is listed by its own path: {found:?}");
}

/// The list says what the run does: each of these calls `session.history.undo`, or nothing, as the check told.
#[test]
fn the_run_reads_a_name_as_the_check_does() {
    let undo = "session.history.undo";
    for (text, calls) in [
        ("{ let session = 1; } session.history.undo();", 1),
        ("let session = 1; fn f() { session.history.undo(); } f();", 1),
        ("let f = || session.history.undo(); let session = 1; f.call();", 1),
        ("{ let session = 1; let f = || session; f.call(); } let g = || session.history.undo(); g.call();", 1),
        ("let view = session; view.history.undo();", 1),
        ("let session = #{ history: #{ undo: || 1 } }; session.history.undo();", 0),
        ("fn f(session) { session.len() } f([1]);", 0),
        ("fn on() { session.history.undo(); } { let session = 1; } on!();", 1),
        ("fn on() { session.len() } let session = [1]; on!();", 0),
        ("let sleep = 1; let q = 2; let safe = 3; session.history.undo();", 1),
    ] {
        let host = Arc::new(FakeHost::default());
        run(text, &host).unwrap_or_else(|fault| panic!("{text}: {fault}"));
        let made = host.calls().into_iter().filter(|call| call.path == undo).count();
        assert_eq!(made, calls, "{text}");
        let found = on_bench(text);
        assert!(check::first_error(&found).is_none(), "{text}: {found:?}");
        let is_listed = found.calls.iter().any(|call| call.path.as_deref() == Some(undo));
        assert!(is_listed || calls == 0, "{text}: {found:?}");
    }
}

#[test]
fn an_area_takes_no_value_and_keeps_its_errors() {
    for (text, says) in [
        ("session = 1;", "`session` is an area of the app"),
        ("pw0 = 1;", "`pw0` is a device"),
        ("let f = || { session = pw0; }; f.call();", "`session` is an area of the app"),
        ("let f = || session.nothing(); f.call();", "`session.nothing` names no command"),
        (
            "let f = || { let g = || session.nothing(); g.call(); }; f.call();",
            "`session.nothing` names no command",
        ),
    ] {
        let found = on_bench(text);
        let error = check::first_error(&found).unwrap_or_else(|| panic!("{text}: {found:?}"));
        assert!(error.message.contains(says), "{text}: {error:?}");
    }
}

#[test]
fn a_dot_after_a_function_named_like_an_area_is_told() {
    let text = "fn session() { 1 } session.history.undo();";
    let found = on_bench(text);
    let says = |noted: &&sw_script::Noted| noted.message.contains("does not reach the app");
    assert_eq!(found.findings.iter().filter(says).count(), 1, "{found:?}");
    let host = Arc::new(FakeHost::default());
    run(text, &host).expect_err("the function has no `history`");
    assert!(host.calls().is_empty(), "and the area is not reached");
}

#[test]
fn words_the_language_needs_cannot_be_names() {
    for word in ["this", "call", "curry", "eval", "Fn"] {
        for text in [
            format!("let {word} = 1;"),
            format!("fn f({word}) {{ 1 }}"),
            format!("for {word} in 0..1 {{ }}"),
        ] {
            assert!(check::first_error(&on_bench(&text)).is_some(), "{text}");
        }
    }
}

/// An area that comes with a new version of the app: a script from before it goes on as it was.
#[test]
fn a_new_area_stops_no_script_from_before() {
    let text = "let extra = #{ on: false }; fn flip(extra) { !extra } extra.on = flip(extra.on); print(extra.on);";
    let before = on_bench(text);
    assert!(before.findings.is_empty() && before.calls.is_empty(), "{before:?}");
    let mut table = (*BENCH).clone();
    let model = table.iter().next().expect("a command").model.clone();
    table.add("extra.", &[], &model);
    let after = Rhai.check(text, ScriptUse::Program, &table);
    assert!(check::first_error(&after).is_none(), "{after:?}");
    assert!(after.calls.is_empty(), "it has no command: {after:?}");
}

/// The gate goes by the path of a command, whatever name the script calls it by.
#[test]
fn a_script_with_names_of_the_app_runs_through_the_gate() {
    let bench = Bench::new();
    let text = r##"let session = pw0; let capture = "ForceOff"; fn view(data) { data.plug.vbus_mode } session.plug.vbus_mode = capture; print(view(session));"##;
    let ended = bench.ended(bench.start(&person(), text, true).expect("it starts"));
    assert_eq!(ended.state, ScriptRunStateOwned::Done);
    assert_eq!(bench.lines(ended.run).last().map(String::as_str), Some("ForceOff"));
    let acts = bench.acts();
    assert!(acts.iter().any(|(actor, path)| *actor == ended.actor && path == crate::gate::VBUS_MODE), "{acts:?}");
}
