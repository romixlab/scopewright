//! Comments, cycle times and tables of values, before and after what they are about.

use sw_dbc::{Database, LABELS_MAX, PROBLEMS_MAX, parse};
use ww_si::Millis;

const MESSAGE: &str = "BO_ 1 M: 8 X\n SG_ S : 0|8@1+ (1,0) [0|0] \"\" X\n";

fn attributes() -> Database {
    let database = parse(include_bytes!("../../../../../fuzz/corpus/dbc/attributes"));
    assert_eq!(database.problems, []);
    database
}

/// What is wrong with `statements`, which start in line 3.
fn told(statements: &str) -> Vec<String> {
    let database = parse(format!("{MESSAGE}{statements}").as_bytes());
    database.problems.iter().map(ToString::to_string).collect()
}

/// The names of the values of the signal `lane`.
fn labels<'d>(database: &'d Database, lane: &str) -> Vec<(i64, &'d str)> {
    let (_, _, signal) = database.find(lane).expect("the signal");
    signal.labels.iter().map(|(value, label)| (*value, label.as_str())).collect()
}

#[test]
fn comments_stand_with_their_message_and_signal() {
    let database = attributes();
    let (_, engine, state) = database.find("Engine.State").expect("the signal");
    assert_eq!(engine.comment, "Sent while the engine runs.\nBO_ 9 is no message here.\nIt stops with it.");
    assert_eq!(state.comment, "Costs 5 € at 20 °C.", "a file in Windows-1252");
    let (_, lamp, state) = database.find("Lamp.State").expect("the signal");
    assert_eq!((lamp.comment.as_str(), state.comment.as_str()), ("", ""));
}

#[test]
fn the_lines_of_a_comment_end_alike() {
    let database = parse(b"BO_ 1 M: 8 X\r\nCM_ BO_ 1 \"One.\r\nTwo.\r\n\";\r\n");
    let message = database.messages.values().next().expect("the message");
    assert_eq!(message.comment, "One.\nTwo.");
}

#[test]
fn a_cycle_time_is_the_messages_own_or_the_default() {
    let database = attributes();
    let cycle = |name: &str| database.messages.values().find(|message| message.name == name).expect("the message").cycle;
    assert_eq!(cycle("Engine"), Some(Millis::new(100)), "the default");
    assert_eq!(cycle("Lamp"), None, "its own 0 is no cycle, and not the default");
    assert_eq!(cycle("Horn"), Some(Millis::new(20)), "of 29 bits");
    assert_eq!(database.messages.len(), 3, "the signals of no message are none");
}

#[test]
fn a_cycle_time_that_does_not_read_is_told_and_is_not_the_default() {
    let file = format!("{MESSAGE}BA_DEF_DEF_ \"GenMsgCycleTime\" 50;\nBA_ \"GenMsgCycleTime\" BO_ 1 -5;\n");
    let database = parse(file.as_bytes());
    let told: Vec<_> = database.problems.iter().map(ToString::to_string).collect();
    assert_eq!(told, ["line 4: a cycle time in whole milliseconds should stand here"]);
    assert_eq!(database.messages.values().next().expect("the message").cycle, None);
}

#[test]
fn a_table_names_the_values_of_each_signal_that_names_it() {
    let database = attributes();
    for lane in ["Engine.State", "Lamp.State"] {
        assert_eq!(labels(&database, lane), [(1, "On"), (0, "Off")], "{lane}");
    }
    assert_eq!(labels(&database, "Engine.Level"), [(-1, "Low"), (0, "Fine")]);
}

#[test]
fn a_table_that_is_missing_or_there_twice_is_told() {
    assert_eq!(told("VAL_ 1 S Gears ;\n"), ["line 3: the file has no table of values Gears"]);
    let twice = "VAL_TABLE_ T 0 \"a\" ;\nVAL_TABLE_ T 0 \"b\" ;\n";
    assert_eq!(told(twice), ["line 4: T is there twice; the first is kept"]);
    assert_eq!(told("VAL_TABLE_ T x \"a\" ;\n"), ["line 3: a number or a semicolon should stand here"]);
}

#[test]
fn tables_named_again_and_again_have_a_limit() {
    let values = (0..LABELS_MAX).map(|value| format!("{value} \"\" ")).collect::<Vec<_>>().concat();
    let signals = (0..200).map(|at| format!(" SG_ S{at} : 0|8@1+ (1,0) [0|0] \"\" X\n")).collect::<Vec<_>>().concat();
    let uses = (0..200).map(|at| format!("VAL_ 1 S{at} T ;\n")).collect::<Vec<_>>().concat();
    let database = parse(format!("VAL_TABLE_ T {values};\nBO_ 1 M: 8 X\n{signals}{uses}").as_bytes());
    let message = database.messages.values().next().expect("the message");
    let named = message.signals.iter().filter(|signal| signal.labels.len() == LABELS_MAX).count();
    assert_eq!(named, 122, "500 000 values, 4 096 for each signal");
    assert_eq!(database.problems.len(), 200 - named);
}

#[test]
fn a_statement_for_nothing_in_the_file_is_told_with_its_line() {
    let statements = "CM_ BO_ 2 \"x\";\nCM_ SG_ 1 T \"x\";\nBA_ \"GenMsgCycleTime\" BO_ 2 5;\nBA_ \"Any\" SG_ 1 T 5;\nVAL_ 1 T 0 \"x\" ;\nCM_ SG_ 1 S \"read\";\n";
    let database = parse(format!("{MESSAGE}{statements}").as_bytes());
    let told: Vec<_> = database.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        [
            "line 3: the file has no message 2",
            "line 4: the message has no signal T",
            "line 5: the file has no message 2",
            "line 6: the message has no signal T",
            "line 7: the message has no signal T",
        ]
    );
    assert_eq!(database.find("M.S").expect("the signal").2.comment, "read");
}

#[test]
fn problems_stand_in_the_order_of_their_lines() {
    let lines = |file: &str| {
        let database = parse(file.as_bytes());
        let lines: Vec<_> = database.problems.iter().map(|problem| problem.line.get()).collect();
        (lines, database.more_problems.get())
    };
    assert_eq!(lines("VAL_ 7 S 0 \"x\" ;\nBO_ x\nCM_ BO_ 7 \"x\";\nBO_ y\n"), (vec![1, 2, 3, 4], 0));
    // each reading of the file finds more than are kept
    let (told, more) = lines(&"CM_ BO_ 7 \"x\";\nBO_ x\n".repeat(PROBLEMS_MAX + 1));
    assert!(told.iter().zip(1..).all(|(line, at)| *line == at), "the first lines: {told:?}");
    assert_eq!((told.len(), usize::try_from(more).expect("a few")), (PROBLEMS_MAX, PROBLEMS_MAX + 2));
}
