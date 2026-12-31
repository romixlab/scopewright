//! What files of real cars have in them, in files made for these tests: some of it other programs read, some of it is wrong.

use sw_can_items::{CAN_NAME_MAX, RawNumber};
use sw_dbc::{Database, parse};
use ww_can_bus::CanId;

/// A signal line `name` of 8 bits from bit `start` on.
fn line(name: &str, start: u16) -> String {
    format!(" SG_ {name} : {start}|8@1+ (1,0) [0|0] \"\" X\n")
}

/// The problems of `database` as they are told.
fn told(database: &Database) -> Vec<String> {
    database.problems.iter().map(ToString::to_string).collect()
}

/// The names of the signals of the first message.
fn names(database: &Database) -> Vec<&str> {
    let message = database.messages.values().next().expect("the message");
    message.signals.iter().map(|signal| signal.name.as_str()).collect()
}

#[test]
fn an_identifier_above_11_bits_without_the_mark_has_29_bits_and_is_noted_once() {
    let signal = line("S", 0);
    let file = format!(
        "BO_ 2047 Short: 8 X\n{signal}BO_ 2048 First: 8 X\n{signal}BO_ 305419896 Second: 8 X\n{signal}BO_ 2147483649 Marked: 8 X\n{signal}\
         CM_ BO_ 2048 \"told\";\nVAL_ 305419896 S 0 \"Off\" ;\n"
    );
    let database = parse(file.as_bytes());
    assert_eq!(told(&database), [""; 0]);
    let id = |name: &str| *database.messages.iter().find(|(_, message)| message.name == name).expect("the message").0;
    assert_eq!(Some(id("Short")), CanId::standard(2047));
    assert_eq!(Some(id("First")), CanId::extended(2048));
    assert_eq!(Some(id("Second")), CanId::extended(305_419_896));
    assert_eq!(Some(id("Marked")), CanId::extended(1));
    assert_eq!(database.find("First.S").expect("the signal").1.comment, "told");
    assert_eq!(database.find("Second.S").expect("the signal").2.labels.len(), 1);
    let note = database.unmarked.expect("the note");
    assert_eq!((note.line.get(), note.messages.get()), (3, 2));
    assert_eq!(
        note.to_string(),
        "2 identifiers, the first in line 3, are above 0x7FF and not marked as 29 bits long; they are read as such"
    );
}

#[test]
fn a_file_that_marks_its_identifiers_has_no_note() {
    let database = parse(b"BO_ 2047 A: 8 X\nBO_ 2147483649 B: 8 X\n");
    assert_eq!((database.messages.len(), database.unmarked), (2, None));
}

#[test]
fn an_identifier_above_29_bits_is_told() {
    let database = parse(b"BO_ 536870911 A: 8 X\nBO_ 536870912 B: 8 X\nBO_ 1075054137 C: 8 X\n");
    assert_eq!(
        told(&database),
        ["line 2: 536870912 is no CAN identifier", "line 3: 1075054137 is no CAN identifier"]
    );
    assert_eq!(database.messages.len(), 1);
}

#[test]
fn the_message_of_signals_without_a_message_is_passed_over_in_both_writings() {
    for number in ["3221225472", "1073741824"] {
        let signal = line("Loose", 0);
        let file = format!("BO_ {number} VECTOR__INDEPENDENT_SIG_MSG: 0 X\n{signal}CM_ SG_ {number} Loose \"told\";\nBO_ 1 M: 8 X\n");
        let database = parse(file.as_bytes());
        assert_eq!((told(&database), database.messages.len(), database.unmarked), (vec![], 1, None), "{number}");
    }
}

#[test]
fn a_second_signal_of_a_name_with_other_bits_gets_another_name() {
    let file = format!(
        "BO_ 1 M: 8 X\n{}{}{}{}VAL_ 1 S 0 \"Off\" ;\n",
        line("S", 0),
        line("S", 8),
        line("S", 0),
        line("S", 16)
    );
    let database = parse(file.as_bytes());
    assert_eq!(names(&database), ["S", "S#2", "S#3"]);
    assert_eq!(
        told(&database),
        [
            "line 3: S is there twice; the second is S#2 here",
            "line 4: S is there twice; the first is kept",
            "line 5: S is there twice; the second is S#3 here"
        ]
    );
    let (_, _, second) = database.find("M.S#2").expect("the signal by the name it has here");
    assert_eq!(second.raw(&[1, 2, 3, 0, 0, 0, 0, 0]), Some(RawNumber::Unsigned(2)));
    assert_eq!(
        database.find("M.S").expect("the first").2.labels.len(),
        1,
        "a statement about the name is about the first"
    );
}

#[test]
fn a_new_name_is_no_longer_than_a_name_may_be() {
    let long = "a".repeat(CAN_NAME_MAX);
    let database = parse(format!("BO_ 1 M: 8 X\n{}{}", line(&long, 0), line(&long, 8)).as_bytes());
    let names = names(&database);
    assert_eq!((names.len(), names[1].len()), (2, CAN_NAME_MAX));
    assert!(names[1].ends_with("a#2"), "{}", names[1]);
}

#[test]
fn a_signal_past_the_end_of_its_message_waits_for_a_longer_frame() {
    let database = parse(format!("BO_ 1 M: 2 X\n{}{}{}", line("In", 0), line("Past", 56), line("Out", 57)).as_bytes());
    assert_eq!(names(&database), ["In", "Past"]);
    assert_eq!(
        told(&database),
        [
            "line 3: Past lies past the end of its message; only a longer frame has it",
            "line 4: Out does not fit into its message"
        ]
    );
    let (_, message, past) = database.find("M.Past").expect("the signal");
    assert_eq!(message.length.get(), 2, "as the file says");
    assert_eq!(past.raw(&[0; 2]), None);
    assert_eq!(past.raw(&[0, 0, 0, 0, 0, 0, 0, 7]), Some(RawNumber::Unsigned(7)));
    // a message of CAN FD has frames of up to 64 bytes
    let long = parse(format!("BO_ 1 M: 24 X\n{}{}", line("Past", 504), line("Out", 505)).as_bytes());
    assert_eq!(names(&long), ["Past"]);
}

#[test]
fn values_without_a_semicolon_end_at_the_next_statement() {
    let file = format!(
        "BO_ 1 M: 8 X\n{}VAL_ 1 S 2 \"On\" 0 \"Off\"\n\nVAL_ 1 S 3 \"Late\"\nCM_ BO_ 1 \"told\";\n",
        line("S", 0)
    );
    let database = parse(file.as_bytes());
    assert_eq!(told(&database), [""; 0]);
    let (_, message, signal) = database.find("M.S").expect("the signal");
    assert_eq!((message.comment.as_str(), signal.labels.len()), ("told", 3));
}

#[test]
fn a_comment_on_a_signal_without_a_name_stands_with_its_message() {
    let both = "CM_ SG_ 1 \"of the frame\";\nCM_ SG_ 2 \"unnamed\";\nCM_ BO_ 2 \"named\";\nCM_ SG_ 2 \"late\";\nCM_ SG_ 3 \"x\";\n";
    let database = parse(format!("BO_ 1 A: 8 X\nBO_ 2 B: 8 X\n{both}").as_bytes());
    let comments: Vec<_> = database.messages.values().map(|message| message.comment.as_str()).collect();
    assert_eq!(comments, ["of the frame", "named"]);
    let unnamed = |line: u32| format!("line {line}: the comment names no signal; it stands with its message");
    assert_eq!(
        told(&database),
        [unnamed(3), unnamed(4), unnamed(6), "line 7: the file has no message 3".to_owned()]
    );
}
