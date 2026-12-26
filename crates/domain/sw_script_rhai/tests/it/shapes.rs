//! Texts of an unusual shape: a callback that uses the value it is called for, long expressions, and many functions.
//! Each gets its answer from the check or the run.

use crate::run;
use std::sync::Arc;
use sw_script::{FakeHost, Fault, FaultKind, Language as _, fake_table};
use sw_script_api::{SCRIPT_TEXT_MAX, ScriptUse, Severity};
use sw_script_rhai::Rhai;

fn ran(text: &str) -> Result<(), Fault> {
    run(text, &Arc::new(FakeHost::default()))
}

/// The errors the check finds in `text`, on the stack of an ordinary thread as in the app.
fn errors(text: &str) -> Vec<String> {
    assert!(text.len() <= SCRIPT_TEXT_MAX, "{} bytes", text.len());
    let found = Rhai.check(text, ScriptUse::Program, &fake_table()).findings;
    let errors = found.into_iter().filter(|found| found.severity == Severity::Error);
    errors.map(|found| found.message).collect()
}

#[test]
fn a_callback_that_uses_the_value_it_is_called_for_is_an_error() {
    for text in [
        "let a = [3, 1, 2]; a.map(|x| a.len());",
        "let a = [3, 1, 2]; a.map(|x| { a.push(x); 0 });",
        "let a = [3, 1, 2]; a.retain(|x| a.len() > x);",
        "let a = [3, 1, 2]; a.sort(|x, y| a[0] - y);",
        "let a = [3, 1, 2]; let f = || a; a[0] = a; a[f.call().len() - 3] = f; a += a;",
        "let m = #{ n: 1 }; m.f = |k| { this.n += m.n; k }; let g = || m; m.f(1);",
    ] {
        let fault = ran(text).expect_err("the value is in use");
        assert_eq!(fault.kind, FaultKind::Script, "{text}: {fault}");
        assert!(fault.message.contains("Data race detected"), "{text}: {fault}");
    }
}

#[test]
fn an_expression_of_thousands_of_parts_is_refused_by_the_check() {
    for text in [
        format!("let x = 0; x{};", "+x".repeat(24_000)),
        format!("let x = 0; x{};", "**x".repeat(16_000)),
        format!("let x = true; x{};", "&&x".repeat(16_000)),
        format!("let x = 0; x{};", ".a".repeat(24_000)),
        format!("let x = 0; x{};", "[0]".repeat(16_000)),
        format!("let x = 0; {}x;", "- ".repeat(24_000)),
        format!("let x = {}", "[".repeat(48_000)),
        format!("let x = 0; if x==1{{}}{}", "else if x==1{}".repeat(3_400)),
    ] {
        let start: String = text.chars().take(24).collect();
        assert_eq!(errors(&text), ["Expression exceeds maximum complexity"], "{start}");
    }
}

#[test]
fn a_text_of_many_functions_is_checked_and_runs() {
    let named: String = (0..250).map(|nth| format!("fn f{nth}(){{ {} }}", "g();".repeat(40))).collect();
    let body = "g();".repeat(15);
    let of_one_name: String = (0..128).map(|nth| format!("fn t{nth}.g(){{{body}}}")).collect();
    for text in [named, of_one_name] {
        assert!(errors(&text).is_empty(), "{:?}", errors(&text));
        ran(&text).expect("it runs");
    }
}
