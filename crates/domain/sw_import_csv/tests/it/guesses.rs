//! What is guessed, how sure it is, and what else fits.

use crate::fuzzed::read;
use sw_import_csv::{
    Choices, CsvError, Decimal, Guessed, Kind, Quote, Role, SAMPLE_BYTES_MAX, Sample, Separator, Sureness, guess, guess_columns,
};

fn guessed(text: &str) -> Guessed {
    guess(Sample { bytes: text.as_bytes(), whole: true }).expect("a table")
}

fn columns(text: &str, choices: &Choices) -> Vec<Vec<String>> {
    let table = read([text.as_bytes()], choices);
    assert_eq!(table.end.map(|report| report.refused.get()), Ok(0));
    table.columns
}

#[test]
fn apostrophes_are_quotes_where_each_closes_what_it_opens() {
    let text = "name,gain\n'a, b',1\n'it''s',2\n";
    let table = guessed(text);
    assert_eq!(table.choices.dialect.quote, Quote::Single);
    assert_eq!(table.why.quote.text, "2 cells stand between apostrophes and none between double quotes");
    assert_eq!(columns(text, &table.choices)[0], ["a, b", "it's"]);

    // an apostrophe that begins a word, or marks a text of a spreadsheet, is none
    for text in ["name,gain\n'tis,1\nb,2\n", "name,gain\n'01,1\n'02,2\n"] {
        assert_eq!(guessed(text).choices.dialect.quote, Quote::Double, "{text:?}");
    }
    let both = guessed("a,b\n\"x\",'y'\n").why.quote;
    assert_eq!((both.sure, both.other.as_deref()), (Sureness::Open, Some("cells stand between apostrophes")));
}

#[test]
fn thousands_are_grouped_by_what_most_numbers_have() {
    let (point, comma) = (Decimal::Point, Decimal::Comma);
    for (cells, decimal, grouping) in [
        (["1,234.5", "1,234,567", "7"], point, Some(',')),
        (["1.234,5", "1.234.567", "7"], comma, Some('.')),
        (["1\u{2009}234.5", "1\u{2009}234\u{2009}567", "7"], point, Some('\u{2009}')),
        (["1\u{202f}234,5", "1\u{202f}234\u{202f}567", "7"], comma, Some('\u{202f}')),
        (["1 234,5", "1 234 567", "7"], comma, Some(' ')),
        (["1'234.5", "1'234'567", "7"], point, Some('\'')),
    ] {
        let text = format!("x;y\n{};a\n{};b\n{};c\n", cells[0], cells[1], cells[2]);
        let table = guessed(&text);
        let dialect = table.choices.dialect;
        assert_eq!((dialect.decimal, dialect.grouping), (decimal, grouping), "{cells:?}");
        assert_eq!(table.why.decimal.sure, Sureness::Sure, "{cells:?}: {}", table.why.decimal);
        assert_eq!(columns(&text, &table.choices)[0], ["1234.5", "1234567", "7"]);
    }
    // between commas, as a spreadsheet writes them
    let text = "x,y\n\"1,234.5\",a\n12,b\n";
    assert_eq!(columns(text, &guessed(text).choices)[0], ["1234.5", "12"]);
}

#[test]
fn digits_grouped_other_than_by_three_are_no_number() {
    let mut table = guessed("x;y\n1,234.5;a\n1,234,567;b\n");
    table.choices.columns[0].kind = Kind::Number;
    let text = "x;y\n1,2,3;a\n0,123;b\n1,2345;c\n,123;d\n1.5,000;e\n-12,345;f\n1e400;g\n";
    let read = read([text.as_bytes()], &table.choices);
    assert_eq!(read.columns[0], ["NaN", "NaN", "NaN", "NaN", "NaN", "-12345", "NaN"]);
    assert_eq!(read.end.map(|report| report.refused.get()), Ok(6));
}

#[test]
fn a_number_with_two_readings_says_both() {
    let table = guessed("x;y\n1,234;a\n2,345;b\n");
    assert_eq!((table.choices.dialect.decimal, table.choices.dialect.grouping), (Decimal::Comma, None));
    let why = &table.why.decimal;
    assert_eq!(why.sure, Sureness::Open);
    assert_eq!(
        why.to_string(),
        "2 of 2 numbers with a mark have a decimal comma, or: \"1,234\" is 1234 with a decimal point and a comma between thousands"
    );
    let why = guessed("x;y\n1.234;a\n2.345;b\n").why.decimal;
    assert_eq!((why.sure, why.other.is_some()), (Sureness::Likely, true));
    // no thousands begin with a zero
    let why = guessed("x;y\n0.234;a\n2.345;b\n").why.decimal;
    assert_eq!((why.sure, why.other), (Sureness::Sure, None));
}

#[test]
fn a_separator_that_ties_with_another_says_so() {
    let table = guessed("1,5;2,5\n3,5;4,5\n");
    assert_eq!(table.choices.dialect.separator, Separator::Semicolon);
    let why = table.why.separator;
    assert_eq!((why.text.as_str(), why.sure), ("2 cells in each of 2 lines", Sureness::Likely));
    assert_eq!(why.other.as_deref(), Some("a comma between the cells, 3 cells in each of 2 lines"));
    assert_eq!(guessed("a,b c\n1,2\n").why.separator.sure, Sureness::Sure);
}

#[test]
fn an_error_belongs_to_the_column_it_names_or_stands_beside() {
    let text = "Load (A),Vout (V),Iin (A),Vout_err (V),± (V),error,sigma of Iin,Iin error (%),stdev of Pin\n\
        1,5,3,0.1,0.2,0.1,0.1,2,4\n2,6,4,0.1,0.2,-0.1,0.1,2,4\n";
    let table = guessed(text);
    let roles: Vec<_> = table.choices.columns.iter().map(|c| c.role.clone()).collect();
    let of = |name: &str| Role::ErrorOf(name.into());
    assert_eq!(
        roles,
        [
            Role::Independent,
            Role::Measured,
            Role::Measured,
            of("Vout"),
            // the column at its left is an error itself
            Role::Measured,
            Role::Measured,
            of("Iin"),
            Role::Measured,
            Role::Measured,
        ]
    );
    let why = |at: usize| table.why.columns[at].role.text.as_str();
    assert_eq!(why(3), "its name is that of \"Vout\" with a word for an error");
    assert_eq!(why(7), "it is named as an error of \"Iin\", but has another unit");

    // beside its values, each to its own; one below zero is a deviation
    let table = guessed("f,gain,err,phase,err,off,err\n1,5,0.1,3,0.2,1,-1\n2,6,0.1,4,0.2,1,1\n");
    let roles: Vec<_> = table.choices.columns.iter().map(|c| c.role.clone()).collect();
    assert_eq!(
        roles[1..],
        [
            Role::Measured,
            of("gain"),
            Role::Measured,
            of("phase"),
            Role::Measured,
            Role::Measured
        ]
    );
    assert_eq!(table.why.columns[2].role.other.as_deref(), Some("measured by itself"));
    assert_eq!(table.choices.check(), Ok(()));
    // a word that only ends so is none
    assert_eq!(guessed("mirr,terror\n5,1\n4,2\n9,2\n").choices.columns[1].role, Role::Measured);
}

#[test]
fn a_column_with_a_few_words_says_how_many_numbers_it_has() {
    let why = guessed("a,b\n1,2\n2,OVL\n3,4\n").why.columns[1].kind.clone();
    assert_eq!(why.to_string(), "\"OVL\" is no number, or: numbers, with 1 of 3 values refused");
}

#[test]
fn thousands_of_equal_names_and_a_long_unit_stay_within_their_limits() {
    let head = vec!["same"; 4000].join(",");
    let table = guessed(&format!("{head}\n{}\n", vec!["1"; 4000].join(",")));
    assert_eq!(table.choices.columns[3999].name, "same 4000");
    assert_eq!(table.choices.check(), Ok(()));
    let table = guessed(&format!("{}ä,x ({})\n1,2\n", "n".repeat(246), "u".repeat(1000)));
    assert_eq!((table.choices.columns[0].name.len(), table.choices.columns[1].unit.as_str()), (246, ""));
    assert_eq!(table.choices.check(), Ok(()));
}

#[test]
fn a_sample_without_a_whole_row_asks_for_more() {
    let error = |bytes: &[u8]| guess(Sample { bytes, whole: false }).expect_err("no row").to_string();
    assert_eq!(error(b"a,b,c"), "the first row is longer than the bytes looked at");
    // of a sample larger than any, the first bytes are looked at
    let long = "1,2\n".repeat(SAMPLE_BYTES_MAX / 4) + "x";
    assert_eq!(guessed(&long).why.separator.text, format!("2 cells in each of {} lines", SAMPLE_BYTES_MAX / 4));
}

#[test]
fn a_corrected_separator_gives_other_columns() {
    let text = "f (Hz);gain\n1,5;2\n2,5;3\n";
    let sample = Sample { bytes: text.as_bytes(), whole: true };
    let first = guessed(text);
    assert_eq!(first.choices.columns.len(), 2);

    let again = guess_columns(sample, first.choices.dialect, first.choices.layout).expect("the same choices");
    assert_eq!(again.choices, first.choices);
    assert_eq!(again.why.columns, first.why.columns);
    assert_eq!(again.why.separator.text, "", "nobody guessed it");

    let whole_lines = sw_import_csv::Dialect { separator: Separator::Pipe, ..first.choices.dialect };
    let one = guess_columns(sample, whole_lines, first.choices.layout).expect("one column");
    assert_eq!(one.choices.columns.len(), 1);
    assert_eq!(one.choices.columns[0].kind, Kind::Text);
}

#[test]
fn columns_are_not_guessed_where_no_line_is_left() {
    let text = "a,b\n1,2\n";
    let sample = Sample { bytes: text.as_bytes(), whole: true };
    let choices = guessed("x\n\n\n\n\n\n1\n").choices;
    assert!(choices.layout.first.get() > 2);
    let layout = sw_import_csv::Layout { head: None, ..choices.layout };
    let error = guess_columns(sample, choices.dialect, layout).expect_err("the text ends before");
    assert!(error.to_string().contains("nothing is left to read"), "{error}");
}

#[test]
fn columns_ask_for_a_longer_sample_where_the_file_goes_on() {
    let choices = guessed("a,b\n1,2\n").choices;
    let layout = sw_import_csv::Layout { head: None, ..choices.layout };
    let short = Sample { bytes: b"a,b\n1,2,", whole: false };
    let error = guess_columns(short, choices.dialect, layout).expect_err("the first row is cut off");
    assert!(matches!(error, CsvError::SampleShort), "{error}");
}
