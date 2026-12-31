//! Selectors under selectors: `SG_MUL_VAL_`.

use sw_dbc::{Database, RANGES_MAX, parse};

/// A message with a selector `P`, a plain signal `S` and one that 0 picks, then `statements` from line 5 on.
fn told(statements: &str) -> (Database, Vec<String>) {
    let signals = " SG_ P M : 0|8@1+ (1,0) [0|0] \"\" X\n SG_ S : 8|8@1+ (1,0) [0|0] \"\" X\n SG_ A m0 : 16|8@1+ (1,0) [0|0] \"\" X\n";
    let database = parse(format!("BO_ 1 M: 8 X\n{signals}{statements}").as_bytes());
    let problems = database.problems.iter().map(ToString::to_string).collect();
    (database, problems)
}

/// The names of the signals of the first message that a frame starting with `data` carries.
fn picked(database: &Database, data: [u8; 2]) -> Vec<&str> {
    let message = database.messages.values().next().expect("the message");
    let data = [data[0], data[1], 0, 0, 0, 0, 0, 0];
    // the names outlive the frame
    let names: Vec<_> = message.picked(&data).map(|signal| signal.name.clone()).collect();
    message
        .signals
        .iter()
        .map(|signal| signal.name.as_str())
        .filter(|name| names.iter().any(|picked| picked == name))
        .collect()
}

#[test]
fn a_selector_under_a_selector_picks_by_its_ranges() {
    let database = parse(include_bytes!("../../../../../fuzz/corpus/dbc/multiplexed"));
    assert_eq!(database.problems, []);
    assert_eq!(
        picked(&database, [0, 3]),
        ["Mode", "Plain", "Always"],
        "Page is not in this frame, so it picks nothing"
    );
    assert_eq!(picked(&database, [1, 3]), ["Mode", "Page", "Wide", "Always"]);
    assert_eq!(picked(&database, [1, 4]), ["Mode", "Page", "Narrow", "Always"]);
    assert_eq!(picked(&database, [1, 5]), ["Mode", "Page", "Wide", "Always"]);
    assert_eq!(picked(&database, [1, 7]), ["Mode", "Page", "Wide", "Always"]);
    assert_eq!(picked(&database, [1, 8]), ["Mode", "Page", "Always"]);
}

#[test]
fn a_selector_that_is_none_is_told_and_the_rest_is_read() {
    let (database, problems) = told("SG_MUL_VAL_ 1 A S 1-1;\nSG_MUL_VAL_ 1 A Q 1-1;\nSG_MUL_VAL_ 1 Z P 1-1;\nSG_MUL_VAL_ 1 S P 2-2;\n");
    assert_eq!(
        problems,
        [
            "line 5: the message has no selector S",
            "line 6: the message has no selector Q",
            "line 7: the message has no signal Z",
        ]
    );
    assert_eq!(picked(&database, [0, 0]), ["P", "A"], "A keeps what its own line says");
    assert_eq!(picked(&database, [2, 0]), ["P", "S"]);
}

#[test]
fn ranges_that_do_not_read_are_told() {
    let expected = "a range of values such as 5-7 should stand here";
    for bad in ["7-5", "5", "a-b", "", "1-1,"] {
        let (_, problems) = told(&format!("SG_MUL_VAL_ 1 A P {bad} ;\n"));
        assert_eq!(problems, [format!("line 5: {expected}")], "{bad:?}");
    }
    let (_, problems) = told("SG_MUL_VAL_ 1 A P 1-1 2-2 ;\n");
    assert_eq!(problems, ["line 5: a comma or a semicolon should stand here"]);
}

#[test]
fn a_second_selector_of_a_signal_is_told_and_the_first_kept() {
    let (database, problems) = told("SG_MUL_VAL_ 1 A P 1-1;\nSG_MUL_VAL_ 1 A P 2-2;\n");
    assert_eq!(problems, ["line 6: A is there twice; the first is kept"]);
    assert_eq!(picked(&database, [1, 0]), ["P", "S", "A"]);
    assert_eq!(picked(&database, [2, 0]), ["P", "S"]);
}

#[test]
fn the_ranges_of_a_signal_have_a_limit() {
    let statement = |ranges: usize| format!("SG_MUL_VAL_ 1 A P {};\n", vec!["1-1"; ranges].join(","));
    assert_eq!(told(&statement(RANGES_MAX)).1, [""; 0]);
    assert_eq!(told(&statement(RANGES_MAX + 1)).1, ["line 5: too many ranges of a selector; this one is left out"]);
}
