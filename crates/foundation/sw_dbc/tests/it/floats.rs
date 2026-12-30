//! Signals that are floats: `SIG_VALTYPE_`.

use sw_dbc::{Database, NumberKind, parse};
use sw_items::can::RawNumber;

/// What the bits of the signal `lane` of `database` are.
fn number(database: &Database, lane: &str) -> NumberKind {
    database.find(lane).expect("the signal").2.number
}

#[test]
fn floats_of_both_lengths_are_read_in_both_byte_orders() {
    let database = parse(include_bytes!("../../../../../fuzz/corpus/dbc/floats"));
    assert_eq!(database.problems, []);
    let (_, _, flow) = database.find("Meter.Flow").expect("the signal");
    let [a, b, c, d] = 1.5_f32.to_le_bytes();
    let raw = flow.raw(&[a, b, c, d, 0, 0, 0, 0]).expect("in the frame");
    assert_eq!(raw, RawNumber::Float(1.5));
    assert_eq!(flow.value(raw), 4.0, "factor and offset hold for a float too");
    let (_, _, energy) = database.find("Total.Energy").expect("the signal");
    assert_eq!(energy.raw(&(-0.1_f64).to_be_bytes()), Some(RawNumber::Float(-0.1)));
    assert_eq!(number(&database, "Meter.Count"), NumberKind::Signed, "0 says a whole number");
}

#[test]
fn a_float_of_another_length_is_told_with_its_line() {
    let file = "BO_ 1 M: 8 X\n SG_ A : 0|16@1+ (1,0) [0|0] \"\" X\n SG_ B : 16|32@1+ (1,0) [0|0] \"\" X\n\
                SIG_VALTYPE_ 1 A : 1;\nSIG_VALTYPE_ 1 B : 2;\nSIG_VALTYPE_ 1 B : 3;\nSIG_VALTYPE_ 1 C : 1;\nSIG_VALTYPE_ 2 A : 1;\n";
    let database = parse(file.as_bytes());
    let told: Vec<_> = database.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        told,
        [
            "line 4: A has not the length of a float; it stays a whole number",
            "line 5: B has not the length of a float; it stays a whole number",
            "line 6: 0, 1 or 2 should stand here",
            "line 7: the message has no signal C",
            "line 8: the file has no message 2",
        ]
    );
    assert_eq!(number(&database, "M.A"), NumberKind::Unsigned);
    assert_eq!(number(&database, "M.B"), NumberKind::Unsigned);
}
