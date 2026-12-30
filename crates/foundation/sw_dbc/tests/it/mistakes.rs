//! A file with mistakes opens as far as it can and names their lines.

use sw_dbc::{Fault, PROBLEMS_MAX, parse};

#[test]
fn each_mistake_is_told_with_its_line_and_the_rest_is_read() {
    let database = parse(include_bytes!("../../../../../fuzz/corpus/dbc/mistakes"));
    let told: Vec<_> = database.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        [
            "line 2: a closing bracket should stand here",
            "line 3: Late does not fit into its message",
            "line 5: 5000 is no CAN identifier",
            "line 7: Fine has not the length of a float; it stays a whole number",
            "line 8: the file has no message 7",
            "line 9: the end of a text in quotes should stand here",
        ]
    );
    let (_, _, fine) = database.find("Engine.Fine").expect("the good signal of a message with bad ones");
    assert_eq!(fine.unit, "°C", "a file in Latin-1");
    assert_eq!(database.messages.len(), 1);
}

#[test]
fn an_open_text_is_told_and_costs_its_statement_alone() {
    let database = parse(b"BO_ 1 M: 8 X\n SG_ A : 0|8@1+ (1,0) [0|0] \"V X\nBO_ 2 N: 8 X\n");
    assert_eq!(database.problems[0].fault, Fault::Expected("the end of a text in quotes"));
    assert_eq!(database.messages.len(), 2);
}

#[test]
fn problems_past_the_limit_are_counted() {
    let database = parse("SG_ A\n".repeat(PROBLEMS_MAX + 5).as_bytes());
    assert_eq!((database.problems.len(), database.more_problems.get()), (PROBLEMS_MAX, 5));
}

#[test]
fn a_name_that_is_there_twice_keeps_the_first() {
    let database = parse(b"BO_ 1 A: 8 X\nBO_ 1 B: 8 X\n SG_ S : 0|8@1+ (1,0) [0|0] \"\" X\n");
    assert_eq!(database.problems.len(), 1, "the signals of the second go with it: {:?}", database.problems);
    let first = database.messages.values().next().expect("the first");
    assert_eq!((first.name.as_str(), first.signals.len()), ("A", 0));
}
