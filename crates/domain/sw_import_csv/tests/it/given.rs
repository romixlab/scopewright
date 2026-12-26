//! A guess beside choices that are made already.

use sw_import_csv::{
    ChoicePart, ColumnChoice, Contradiction, CsvError, Decimal, Encoding, Given, Guessed, Kind, LineNumber, NAME_BYTES_MAX, Part, Quote,
    Reason, Role, SAMPLE_LINES_MAX, Sample, Separator, clean_names, guess, guess_columns, guess_with,
};

/// Comments, a head with units, decimal commas and a column of text.
const BENCH: &str = "# made by a bench\nLoad (A);Vout (V);note\n0,5;5,01;first\n1,0;4,98;second\n1,5;4,95;third\n";

fn whole(text: &str) -> Sample<'_> {
    Sample { bytes: text.as_bytes(), whole: true }
}

fn beside(text: &str, given: Given) -> Guessed {
    guess_with(whole(text), &given).expect("a table")
}

fn line(at: u64) -> LineNumber {
    LineNumber::try_new(at).expect("lines are counted from 1")
}

fn names(guessed: &Guessed) -> Vec<&str> {
    guessed.choices.columns.iter().map(|column| column.name.as_str()).collect()
}

#[test]
fn with_nothing_given_it_is_the_guess() {
    for text in [BENCH, "a,b\n1,2\n", "one\ntwo\n", "\"x\"\t'y'\n1\t2\n"] {
        assert_eq!(guess_with(whole(text), &Given::default()), guess(whole(text)), "{text:?}");
    }
    assert_eq!(guess_with(whole("\n"), &Given::default()), Err(CsvError::Empty));
}

#[test]
fn a_choice_given_as_guessed_changes_nothing_and_has_no_reason() {
    let guessed = guess(whole(BENCH)).expect("a table");
    let (dialect, layout) = (guessed.choices.dialect, guessed.choices.layout);
    let none = Given::default();
    let given = [
        Given { encoding: Some(dialect.encoding), ..none },
        Given { separator: Some(dialect.separator), ..none },
        Given { quote: Some(dialect.quote), ..none },
        Given { decimal: Some(dialect.decimal), ..none },
        Given { comment: Part::Is('#'), ..none },
        Given { head: layout.head.map_or(Part::Absent, Part::Is), ..none },
        Given { units: Part::Absent, ..none },
        Given { first: Some(layout.first), ..none },
    ];
    for given in given {
        assert_eq!(beside(BENCH, given).choices, guessed.choices, "{given:?}");
    }
    let is_empty = |given: Given, reason: fn(&Guessed) -> &Reason| {
        assert_eq!(*reason(&beside(BENCH, given)), Reason::default(), "{given:?}");
        assert!(!reason(&guessed).text.is_empty(), "a guess without a reason: {given:?}");
    };
    is_empty(Given { encoding: Some(Encoding::Utf8), ..none }, |guessed| &guessed.why.encoding);
    is_empty(Given { separator: Some(Separator::Semicolon), ..none }, |guessed| &guessed.why.separator);
    is_empty(Given { quote: Some(Quote::Double), ..none }, |guessed| &guessed.why.quote);
    // one reason for the decimal sign and the groups of digits, so both have to be given
    let decimal = Given { decimal: Some(Decimal::Comma), grouping: Part::Absent, ..none };
    is_empty(decimal, |guessed| &guessed.why.decimal);
    is_empty(Given { head: Part::Is(line(2)), ..none }, |guessed| &guessed.why.head);
    is_empty(Given { units: Part::Absent, ..none }, |guessed| &guessed.why.units);
}

#[test]
fn what_is_not_given_is_guessed_beside_what_is() {
    let text = "1,5;2,5\n3,5;4,5\n";
    let none = Given::default();
    let guessed = guess(whole(text)).expect("a table").choices;
    assert_eq!((guessed.dialect.separator, guessed.dialect.decimal), (Separator::Semicolon, Decimal::Comma));

    // commas between the cells leave points before the decimals
    let commas = beside(text, Given { separator: Some(Separator::Comma), ..none });
    assert_eq!(commas.choices.dialect.decimal, Decimal::Point);
    assert_eq!(commas.choices.columns.len(), 3);
    assert_eq!(commas.choices.check(), Ok(()));

    // and commas before the decimals leave none between the cells
    let one_column = "1,5\n2,5\n";
    assert_eq!(guess(whole(one_column)).expect("a table").choices.columns.len(), 2);
    for given in [
        Given { decimal: Some(Decimal::Comma), ..none },
        Given { grouping: Part::Is('.'), ..none },
    ] {
        let decimals = beside(one_column, given).choices;
        assert_eq!(decimals.dialect.decimal, Decimal::Comma, "{given:?}");
        assert_eq!(
            (decimals.columns.len(), decimals.columns.first().map(|c| c.kind)),
            (1, Some(Kind::Number)),
            "{given:?}"
        );
        assert_eq!(decimals.check(), Ok(()), "{given:?}");
    }

    // a line that begins with # is a row where there are no comments
    let hash = "#1;2\n#3;4\n5;6\n";
    let rows = beside(hash, Given { comment: Part::Absent, ..none });
    assert_eq!((rows.choices.dialect.comment, rows.choices.layout.first.get()), (None, 1));
}

#[test]
fn the_lines_given_say_where_the_parts_are() {
    let none = Given::default();
    let text = "apples;pears\nred;green\n1;2\n3;4\n";

    let units = beside(text, Given { units: Part::Is(line(2)), ..none });
    let layout = units.choices.layout;
    assert_eq!((layout.head, layout.units, layout.first), (Some(line(1)), Some(line(2)), line(3)));
    let symbols: Vec<_> = units.choices.columns.iter().map(|column| column.unit.as_str()).collect();
    assert_eq!(symbols, ["red", "green"]);

    let second = beside(text, Given { head: Part::Is(line(2)), ..none });
    assert_eq!(names(&second), ["red", "green"]);
    assert_eq!(second.choices.layout.first, line(3));

    let headless = beside(text, Given { head: Part::Absent, ..none });
    assert_eq!((headless.choices.layout.head, names(&headless)), (None, vec!["column 1", "column 2"]));

    let later = beside(text, Given { first: Some(line(4)), ..none });
    assert_eq!((later.choices.layout.head, later.choices.layout.first), (Some(line(1)), line(4)));
}

#[test]
fn with_all_of_the_text_given_the_columns_are_those_of_guess_columns() {
    let guessed = guess(whole(BENCH)).expect("a table").choices;
    let (dialect, layout) = (guessed.dialect, guessed.layout);
    let given = Given {
        encoding: Some(dialect.encoding),
        separator: Some(Separator::Tab),
        quote: Some(Quote::Off),
        decimal: Some(dialect.decimal),
        grouping: Part::Absent,
        comment: Part::Is('#'),
        head: Part::Is(line(2)),
        units: Part::Absent,
        first: Some(layout.first),
    };
    let with = beside(BENCH, given);
    let dialect = sw_import_csv::Dialect {
        separator: Separator::Tab,
        quote: Quote::Off,
        grouping: None,
        ..dialect
    };
    assert_eq!(with, guess_columns(whole(BENCH), dialect, layout).expect("a table"));
}

#[test]
fn lines_that_leave_nothing_to_read_are_refused() {
    let given = Given { first: Some(line(99)), ..Given::default() };
    assert_eq!(
        guess_with(whole("1;2\n3;4\n"), &given),
        Err(CsvError::Choices("nothing is left to read from line 99 on".into()))
    );
    let sample = Sample { bytes: b"1;2\n3;4\n", whole: false };
    assert_eq!(guess_with(sample, &given), Err(CsvError::SampleShort));
}

#[test]
fn a_contradiction_names_the_part_to_change() {
    let choices = guess(whole(BENCH)).expect("a table").choices;
    assert_eq!(choices.contradiction(), None);
    let part = |change: fn(&mut sw_import_csv::Choices)| {
        let mut changed = choices.clone();
        change(&mut changed);
        let Contradiction { part, why } = changed.contradiction().expect("a contradiction");
        assert_eq!(changed.check(), Err(CsvError::Choices(why)));
        part
    };
    assert_eq!(part(|c| c.dialect.separator = Separator::Comma), ChoicePart::Decimal);
    assert_eq!(part(|c| c.dialect.grouping = Some(',')), ChoicePart::Grouping);
    assert_eq!(part(|c| c.dialect.comment = Some(';')), ChoicePart::Comment);
    assert_eq!(part(|c| c.layout.head = Some(c.layout.first)), ChoicePart::Head);
    assert_eq!(part(|c| c.layout.units = Some(c.layout.first)), ChoicePart::Units);
    assert_eq!(part(|c| c.columns.clear()), ChoicePart::Columns);
}

#[test]
fn names_that_mislead_are_cleaned_and_stay_apart() {
    let column = |name: &str, unit: &str, role| ColumnChoice {
        name: name.into(),
        unit: unit.into(),
        kind: Kind::Number,
        role,
        kept: true,
    };
    let long = "n".repeat(NAME_BYTES_MAX);
    let mut columns = [
        column("a\u{202e}b", "\u{202e}V", Role::Measured),
        column("a b", "V", Role::Measured),
        column("\u{202e}", "", Role::ErrorOf("a\u{202e}b".into())),
        column(&long, "", Role::ErrorOf("a b".into())),
        column(&format!("\u{202e}{long}"), "", Role::Measured),
    ];
    clean_names(&mut columns, |c| c == '\u{202e}');
    let [first, second, third, fourth, fifth] = &columns;
    assert_eq!((first.name.as_str(), first.unit.as_str()), ("a b 2", "V"));
    assert_eq!((second.name.as_str(), third.name.as_str()), ("a b", "column"));
    assert_eq!(third.role, Role::ErrorOf("a b 2".into()));
    assert_eq!(fourth.role, Role::ErrorOf("a b".into()));
    assert_ne!(fourth.name, fifth.name);
    assert!(fifth.name.len() <= NAME_BYTES_MAX, "{} bytes", fifth.name.len());
}

#[test]
fn a_sample_is_cut_behind_its_last_line_end_that_counts() {
    let exact = "1\n".repeat(SAMPLE_LINES_MAX);
    let kept = whole(&exact).first_lines();
    assert_eq!((kept.bytes.len(), kept.whole), (exact.len(), true));

    let more = format!("{exact}2\n3\n");
    let cut = whole(&more).first_lines();
    assert_eq!((cut.bytes, cut.whole), (exact.as_bytes(), false));

    // the zero behind the line end of UTF-16 stays
    let wide: Vec<u8> = more.bytes().flat_map(|byte| [byte, 0]).collect();
    let cut = Sample { bytes: &wide, whole: true }.first_lines();
    assert_eq!((cut.bytes.len(), cut.whole), (exact.len() * 2, false));
}

#[test]
fn brackets_with_nothing_but_space_in_them_are_no_unit() {
    let text = "a,b,c\n( ),[  ],( V )\n1,2,3\n2,3,4\n";
    let given = Given {
        head: Part::Is(line(1)),
        units: Part::Is(line(2)),
        ..Given::default()
    };
    let guessed = beside(text, given);
    let units: Vec<_> = guessed.choices.columns.iter().map(|column| column.unit.as_str()).collect();
    assert_eq!(units, ["", "", "V"]);
}
