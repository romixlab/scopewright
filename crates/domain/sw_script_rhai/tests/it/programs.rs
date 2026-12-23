//! What a program does with commands, streams, quantities and its end.

use crate::{printed, run};
use std::sync::Arc;
use sw_script::{Args, FakeHost, FaultKind, HostError, Op, Value};

#[test]
fn commands_are_called_by_path_also_inside_a_function() {
    let host = Arc::new(FakeHost::default());
    run(r#"fn again() { session.history.undo(); } again(); session.new("bench");"#, &host).expect("it runs");
    let calls = host.calls();
    let paths: Vec<_> = calls.iter().map(|call| call.path.as_str()).collect();
    assert_eq!(paths, ["session.history.undo", "session.new"]);
    assert_eq!(calls[1].op, Op::Call(Args::Positional(vec![Value::Text("bench".to_owned())])));
}

#[test]
fn arguments_go_by_name_from_a_map() {
    let host = Arc::new(FakeHost::default());
    run(r#"session.new(#{ name: "bench" });"#, &host).expect("it runs");
    let named = Args::Named(vec![("name".to_owned(), Value::Text("bench".to_owned()))]);
    assert_eq!(host.calls()[0].op, Op::Call(named));
}

#[test]
fn an_error_of_a_command_has_its_line_and_can_be_caught() {
    let refused = || Err(HostError::Failed("the person said no".to_owned()));
    let host = Arc::new(FakeHost::default());
    host.answer("session.history.undo", refused());
    let fault = run("let a = 1;\nsession.history.undo();", &host).expect_err("the command failed");
    assert_eq!(fault.kind, FaultKind::Script);
    assert_eq!(fault.message, "the person said no");
    assert_eq!(fault.at.expect("it has a place").line, 2);

    host.answer("session.history.undo", refused());
    run("try { session.history.undo(); } catch (why) { print(why); }", &host).expect("it catches it");
    assert_eq!(host.lines(), ["the person said no"]);
}

#[test]
fn a_stop_in_a_command_cannot_be_caught() {
    let host = Arc::new(FakeHost::default());
    host.answer("session.history.undo", Err(HostError::Stopped));
    let text = r#"on_end(|| print("off")); try { session.history.undo(); } catch { } print("went on");"#;
    assert_eq!(run(text, &host).expect_err("it is stopped").kind, FaultKind::Stopped);
    assert_eq!(host.lines(), ["off"]);
}

#[test]
fn a_name_that_is_no_command_is_an_error() {
    let host = Arc::new(FakeHost::default());
    let fault = run("session.histroy.undo();", &host).expect_err("there is none");
    assert!(fault.message.contains("session.histroy"), "{fault:?}");
    assert!(host.calls().is_empty());
}

#[test]
fn quantities_add_and_compare_in_any_prefix() {
    let text = r#"print(q("3.3 V") + q("200 mV")); print(q("1 V") > q("999 mV")); print(q("1 V") == q("1000 mV"));"#;
    let lines = printed(text);
    assert_eq!(lines, ["3.5 V", "true", "true"]);
}

#[test]
fn a_sum_has_no_float_error() {
    assert_eq!(
        printed(r#"print(q("0.1 V") + q("0.2 V")); print(q("0.3 V") == q("0.1 V") + q("200 mV"));"#),
        ["0.3 V", "true"]
    );
}

#[test]
fn quantities_of_two_dimensions_do_not_add() {
    let host = Arc::new(FakeHost::default());
    for text in [r#"q("1 V") + q("1 A")"#, r#"q("1 V") < q("1 s")"#, r#"q("fast")"#] {
        run(text, &host).expect_err(text);
    }
}

#[test]
fn time_moves_with_a_sleep() {
    let text = r#"let from = now(); sleep(q("250 ms")); let took = now() - from; print(took == q("0.25 s"));"#;
    assert_eq!(printed(text), ["true"]);
}

#[test]
fn a_cleanup_sees_what_it_captured_and_runs_after_an_error() {
    let host = Arc::new(FakeHost::default());
    let fault = run(r#"let rail = "5 V"; on_end(|| print(rail)); throw "broken";"#, &host).expect_err("it threw");
    assert_eq!(fault.message, "broken");
    assert_eq!(host.lines(), ["5 V"]);
}

#[test]
fn progress_is_told() {
    let host = Arc::new(FakeHost::default());
    run("progress(3, 10);", &host).expect("it runs");
    let told = host.progress_said().expect("it said so");
    assert_eq!((told.done.get(), told.of.get()), (3, 10));
}
