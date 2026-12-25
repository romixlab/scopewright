//! Files as programs write them, guessed, previewed and read.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use sw_import_csv::{
    Block, Cells, Choices, CsvError, DateForm, Decimal, Encoding, Kind, LINE_BYTES_MAX, Quote, Reader, Report, Role, Sample, Separator,
    guess, preview,
};

fn whole(text: &str) -> Sample<'_> {
    Sample { bytes: text.as_bytes(), whole: true }
}

/// Reads `text` in pieces of `piece` bytes into one list of cells per column.
fn read_in(text: &str, choices: &Choices, piece: usize) -> Result<(Vec<Vec<String>>, Report), CsvError> {
    let mut columns = vec![Vec::new(); choices.columns.iter().filter(|c| c.kept).count()];
    let mut add = |block: Block| {
        for (all, cells) in columns.iter_mut().zip(block.columns) {
            match cells {
                Cells::Numbers(numbers) => all.extend(numbers.iter().map(f64::to_string)),
                Cells::Dates(dates) => all.extend(dates.iter().map(|d| d.map_or("none".into(), |d| d.to_string()))),
                Cells::Texts(texts) => all.extend(texts.into_iter().map(|t| t.unwrap_or("none".into()))),
            }
        }
    };
    let mut reader = Reader::new(choices.clone())?;
    for bytes in text.as_bytes().chunks(piece) {
        add(reader.read(bytes)?);
    }
    let (last, report) = reader.finish()?;
    add(last);
    Ok((columns, report))
}

#[test]
fn an_instrument_file_with_comments_units_and_gaps() {
    let text = "\u{feff}# made by a bench\r\n\r\nLoad (A);Vout [V];Vout [V];\"note; free\"\r\n0,5;5,01;5;\r\n1,0;n/a;;\"warm, \"\"very\"\"\r\nstill\"\r\n1,5;see note;5\r\n";
    let guessed = guess(whole(text)).expect("a table");
    let choices = &guessed.choices;
    assert_eq!((choices.dialect.separator, choices.dialect.decimal), (Separator::Semicolon, Decimal::Comma));
    let names: Vec<_> = choices.columns.iter().map(|c| (c.name.as_str(), c.unit.as_str(), &c.role)).collect();
    let (set, measured, label) = (&Role::Independent, &Role::Measured, &Role::Label);
    assert_eq!(
        names,
        [
            ("Load", "A", set),
            ("Vout", "V", label),
            ("Vout 2", "V", measured),
            ("note; free", "", label)
        ]
    );
    assert_eq!(guessed.why.columns[1].kind, "\"see note\" is no number");
    assert_eq!((choices.layout.head.map(|l| l.get()), choices.layout.first.get()), (Some(3), 4));

    // corrected: numbers after all, and the note in the last line is refused with its line
    let mut choices = choices.clone();
    choices.columns[1].kind = Kind::Number;
    let shown = preview(whole(text), &choices).expect("a preview");
    assert_eq!(
        (shown.rows.len(), shown.rows[2].cells[1].refused, shown.rows[2].cells[3].text.as_str()),
        (3, true, "")
    );
    let (columns, report) = read_in(text, &choices, 4096).expect("read");
    assert_eq!(columns[0], ["0.5", "1", "1.5"]);
    assert_eq!(columns[1], ["5.01", "NaN", "NaN"]);
    assert_eq!(columns[3], ["none", "warm, \"very\"\r\nstill", "none"]);
    assert_eq!((report.rows.get(), report.missing.get(), report.refused.get(), report.short.get()), (3, 4, 1, 1));
    assert_eq!((report.first_refused[0].line.get(), report.first_refused[0].text.as_str()), (7, "see note"));

    // the same whatever pieces it comes in
    for piece in 1..9 {
        assert_eq!(read_in(text, &choices, piece), Ok((columns.clone(), report.clone())), "pieces of {piece}");
    }
}

#[test]
fn units_in_a_row_of_their_own_and_times() {
    let guessed = guess(whole("time\tCH1\n(ms)\t(mV)\n0\t12.5\n1\t-3e2\n")).expect("a table");
    let units: Vec<_> = guessed.choices.columns.iter().map(|c| c.unit.as_str()).collect();
    assert_eq!((units, guessed.choices.layout.units.map(|l| l.get())), (vec!["ms", "mV"], Some(2)));
    assert_eq!(
        guessed.times.map(|t| (t.column.get(), t.why)),
        Some((0, "the column is named \"time\" and counts ms".into()))
    );

    let text = "25.12.2026 14:03,1\n26.12.2026 00:00:01.5,2\n";
    let guessed = guess(whole(text)).expect("a table");
    assert_eq!(
        (guessed.choices.layout.head, guessed.choices.columns[0].kind),
        (None, Kind::Date(DateForm::DayFirst))
    );
    assert_eq!(guessed.times.map(|t| t.why), Some("the column holds dates".into()));
    let mut reader = Reader::new(guessed.choices).expect("a reader");
    let block = reader.read(text.as_bytes()).expect("two rows");
    let Cells::Dates(dates) = &block.columns[0] else {
        panic!("no dates")
    };
    // date -u -d "2026-12-25 14:03" +%s
    let nanos: Vec<_> = dates.iter().flatten().map(|d| d.raw()).collect();
    assert_eq!(nanos, [1_798_207_380_000_000_000, 1_798_243_201_500_000_000]);
}

#[test]
fn a_date_is_read_by_its_zone_or_the_one_chosen() {
    let text = "2026-12-25T14:03:05.25Z\n2026-12-25 15:03:05.25 +01:00\n2026-12-25 15:03:05.25\n2026-02-30\n26-12-25\n";
    let mut choices = guess(whole("at\n2026-12-25\n")).expect("a table").choices;
    choices.utc_offset = sw_import_csv::UtcOffset::new(60);
    choices.layout.first = choices.layout.head.take().expect("a head");
    let mut reader = Reader::new(choices).expect("a reader");
    let block = reader.read(text.as_bytes()).expect("five rows");
    let Cells::Dates(dates) = &block.columns[0] else {
        panic!("no dates")
    };
    let at = Some(1_798_207_385_250_000_000);
    assert_eq!(dates.iter().map(|d| d.map(|d| d.raw())).collect::<Vec<_>>(), [at, at, at, None, None]);
    assert_eq!(reader.report().refused.get(), 2);
}

#[test]
fn a_sample_leaves_out_the_line_it_cuts() {
    let guessed = guess(Sample { bytes: b"a,b\n1,2\n3,4\n5,x", whole: false }).expect("a table");
    assert_eq!(guessed.choices.columns[1].kind, Kind::Number);
    let shown = preview(Sample { bytes: b"a,b\n1,2\n3,", whole: false }, &guessed.choices).expect("a preview");
    assert_eq!(shown.rows.len(), 1);
}

#[test]
fn a_column_left_out_keeps_the_places_of_the_others() {
    let mut choices = guess(whole("a,b,c\n1,2,3\n")).expect("a table").choices;
    choices.columns[1].kept = false;
    let (columns, _) = read_in("a,b,c\n1,2,3\n4,5,6,7\n", &choices, 100).expect("read");
    assert_eq!(columns, [["1", "4"], ["3", "6"]]);
}

#[test]
fn broken_files_are_refused_with_their_line() {
    let choices = guess(whole("a,b\n1,2\n")).expect("a table").choices;
    let error = |text: &str| read_in(text, &choices, 1 << 16).expect_err("refused").to_string();
    assert_eq!(error("a,b\n1,2\n\"3,4\n"), "a quote in line 3 is never closed");
    assert_eq!(
        error(&format!("a,b\n\"{}", "x\n".repeat(LINE_BYTES_MAX))),
        "line 2 is too long, or a quote in it is never closed"
    );
    assert_eq!(error(&",".repeat(5000)), "line 1 has too many columns");
    let mut reader = Reader::new(choices.clone()).expect("a reader");
    assert_eq!(reader.read(b"a,b\n\xff,1\n").expect_err("refused").to_string(), "line 2 is no UTF-8 text");
    assert_eq!(guess(whole("\n\n")), Err(CsvError::Empty));
    let mut other = choices;
    other.dialect.encoding = Encoding::Utf16Le;
    assert_eq!(Reader::new(other).map(|_| ()), Err(CsvError::Encoding(Encoding::Utf16Le)));
}

#[test]
fn choices_that_contradict_each_other_are_refused() {
    let choices = guess(whole("a,b\n1,2\n")).expect("a table").choices;
    let refused = |change: fn(&mut Choices)| {
        let mut choices = choices.clone();
        change(&mut choices);
        choices.check().expect_err("refused").to_string()
    };
    assert_eq!(refused(|c| c.columns[1].name = "a".into()), "two columns are named \"a\"");
    assert_eq!(refused(|c| c.columns.iter_mut().for_each(|c| c.kept = false)), "no column is kept");
    assert_eq!(
        refused(|c| c.dialect.decimal = Decimal::Comma),
        "a comma can't stand between cells and before decimals"
    );
    assert_eq!(
        refused(|c| c.columns[1].role = Role::ErrorOf("c".into())),
        "\"b\" is the error of \"c\", which is no other column kept"
    );
    let mut plain = choices.clone();
    plain.dialect.quote = Quote::Off;
    assert_eq!(plain.check(), Ok(()));
}
