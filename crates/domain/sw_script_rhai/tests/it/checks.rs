//! What the check of a text finds without running it.

use sw_script::{Checked, Language, check, effects, fake_table};
use sw_script_api::ScriptUse;
use sw_script_rhai::Rhai;

fn checked(text: &str, used_as: ScriptUse) -> Checked {
    Rhai.check(text, used_as, &fake_table())
}

#[test]
fn a_call_is_named_with_its_line_wherever_it_stands() {
    let text = "fn undo() {\n    if true { session.history.undo(); }\n}\nundo();\non_end(|| session.new(\"a\"));";
    let found = checked(text, ScriptUse::Program);
    assert!(check::first_error(&found).is_none(), "{found:?}");
    let mut named: Vec<_> = found.calls.iter().map(|call| (call.path.clone().expect("it is named"), call.at.line)).collect();
    named.sort();
    assert_eq!(named, [("session.history.undo".to_owned(), 2), ("session.new".to_owned(), 5)]);
    assert!(found.has_on_end);
}

#[test]
fn a_wrong_name_and_a_wrong_text_are_errors_with_their_place() {
    for (text, line) in [("let a = 1;\nsession.histroy.undo();", 2), ("let a = 1;\nlet b = ;", 2)] {
        let found = checked(text, ScriptUse::Program);
        let error = check::first_error(&found).expect(text);
        assert_eq!(error.at.expect("it has a place").line, line, "{text}");
    }
}

#[test]
fn a_variable_with_a_name_of_the_app_is_an_error() {
    let texts = [
        "let session = 1;",
        "for session in 0..3 { }",
        "fn f(session) { }",
        "session = 1;",
        "try { } catch (session) { }",
    ];
    for text in texts {
        let found = checked(text, ScriptUse::Program);
        assert!(check::first_error(&found).is_some(), "{text}: {found:?}");
    }
}

#[test]
fn every_command_of_the_app_can_be_written() {
    let table = fake_table();
    let paths = table.iter().map(|command| command.path.as_str()).filter(|path| !path.contains('['));
    let wrong: Vec<_> = paths
        .filter(|path| check::first_error(&Rhai.check(&format!("{path};"), ScriptUse::Program, &table)).is_some())
        .collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
fn a_call_through_a_variable_is_listed_as_unnamed() {
    let found = checked("let history = session.history; history.undo();", ScriptUse::Program);
    let unnamed: Vec<_> = found.calls.iter().filter(|call| call.path.is_none()).collect();
    assert_eq!(unnamed.len(), 1, "{found:?}");
    assert!(effects::risky(&found.calls).is_empty(), "no list covers it, so the gate asks");
}

#[test]
fn an_analysis_and_a_decoder_need_their_function() {
    for used_as in [ScriptUse::Analysis, ScriptUse::Decoder] {
        assert!(check::first_error(&checked("let a = 1;", used_as)).is_some(), "{used_as:?}");
    }
    assert!(check::first_error(&checked("fn analyse(input, settings) { }", ScriptUse::Analysis)).is_none());
}
