//! The reader of CSV gives what `sw_import_csv` gives, read directly.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod direct;

use std::cell::RefCell;
use std::ops::ControlFlow;

use direct::{all_set, cells_of, columns_of, corpus, directly, guessed, info, read, same, same_refusal, sent, taken};
use eventfull_reader_module::api::{FileHeadOwned, FileInfoOwned, HEAD_BYTES_MAX, RequestOwned, RestOwned, Sure, WantedOwned};
use eventfull_reader_module::module_api::misleads;
use eventfull_reader_module::tables::{ColumnAt, JobErrorOwned, NoteLevel, NoteOwned, Place, Role as SentRole};
use eventfull_table_host::{ByteSource, NoRecordings, Opening, OwnError, Progress, recognise};
use futures_lite::future::block_on;
use sw_import_csv::{
    Choices, ColumnChoice, DateForm, Dialect, Kind, LINE_BYTES_MAX, LineNumber, Reason, Role, Sample, Separator, Sureness, UtcOffset,
    clean_names, guess_columns,
};
use sw_readers::{
    CsvColumnOwned, CsvDecimal, CsvEncoding, CsvKind, CsvLine, CsvQuote, CsvRoleOwned, CsvSeparator, CsvSettingsOwned, built_in,
};
use wire_weaver::CallContext;
use ww_si::IndexFrom1;

const TABLE: Place = Place::Table(0);
/// A column of errors and one of text.
const GAINS: &str = "f,gain,gain_err,note\n1,5,0.1,a\n2,6,0.2,b\n";

/// A correction of the column number `at`, 1 the leftmost, that corrects nothing yet.
fn column(at: u16) -> CsvColumnOwned {
    CsvColumnOwned {
        column: IndexFrom1::try_new(at).expect("counted from 1"),
        name: None,
        unit: None,
        kind: None,
        role: None,
        kept: None,
    }
}

fn with_columns(columns: Vec<CsvColumnOwned>) -> CsvSettingsOwned {
    CsvSettingsOwned { columns, ..CsvSettingsOwned::default() }
}

fn at_column(column: u16) -> Place {
    Place::Column(ColumnAt { table: 0, column })
}

/// The notes that tell `reason`.
fn told<'a>(notes: &'a [NoteOwned], reason: &Reason, place: Place) -> Vec<&'a NoteOwned> {
    notes
        .iter()
        .filter(|note| note.place == place && note.text.ends_with(&format!(": {reason}.")))
        .collect()
}

#[test]
fn it_reads_the_corpus_as_the_import_does() {
    for (name, bytes) in corpus() {
        match guessed(&bytes) {
            Ok(guessed) => {
                same(&name, &bytes, &CsvSettingsOwned::default(), &guessed.choices);
            }
            Err(error) => same_refusal(&name, &bytes, &CsvSettingsOwned::default(), &error),
        }
    }
}

#[test]
fn every_guess_is_told_with_its_reason_where_it_belongs() {
    for (name, bytes) in corpus() {
        let Ok(guessed) = guessed(&bytes) else { continue };
        let (found, ..) = taken(&bytes, &CsvSettingsOwned::default()).expect("a table");
        let why = &guessed.why;
        let of_text = [&why.encoding, &why.separator, &why.quote, &why.decimal, &why.head, &why.units].map(|reason| (reason, TABLE));
        let of_columns = (0..)
            .zip(&why.columns)
            .flat_map(|(at, why)| [&why.kind, &why.role].map(|reason| (reason, at_column(at))));
        let times = guessed
            .times
            .as_ref()
            .map(|times| (&times.why, at_column(u16::try_from(times.column.get()).expect("few columns"))));
        for (reason, place) in of_text.into_iter().chain(of_columns).chain(times).filter(|(reason, _)| !reason.text.is_empty()) {
            let notes = told(&found.notes, reason, place);
            assert!(!notes.is_empty(), "{name}: {reason} at {place:?} is not told: {found:?}");
            let level = if reason.sure == Sureness::Open {
                NoteLevel::Doubtful
            } else {
                NoteLevel::Told
            };
            assert!(notes.iter().any(|note| note.level == level), "{name}: {reason}: {notes:?}");
        }
    }
}

#[test]
fn an_open_guess_is_doubtful_at_its_column_until_it_is_set() {
    let text = "v,when\n1,03/04/2026\n2,05/06/2026\n";
    let (found, ..) = read(text, &CsvSettingsOwned::default());
    let doubtful: Vec<_> = found.notes.iter().filter(|note| note.level == NoteLevel::Doubtful).collect();
    assert_eq!(doubtful.iter().map(|note| note.place).collect::<Vec<_>>(), [at_column(1)], "{doubtful:?}");
    assert!(doubtful[0].text.contains(", or: "), "{}", doubtful[0].text);

    let mut choices = guessed(text.as_bytes()).expect("a table").choices;
    for (kind, form) in [
        (CsvKind::DayFirstDate, DateForm::DayFirst),
        (CsvKind::MonthFirstDate, DateForm::MonthFirst),
    ] {
        choices.columns[1].kind = Kind::Date(form);
        let settings = with_columns(vec![CsvColumnOwned { kind: Some(kind), ..column(2) }]);
        let (found, ..) = same("dates", text.as_bytes(), &settings, &choices);
        assert!(found.notes.iter().all(|note| note.level != NoteLevel::Doubtful), "{:?}", found.notes);
    }
}

#[test]
fn what_is_set_of_the_text_is_kept_to() {
    let separators = [
        Separator::Comma,
        Separator::Semicolon,
        Separator::Tab,
        Separator::Pipe,
        Separator::Spaces,
    ];
    let mut tables = 0;
    for (name, bytes) in corpus() {
        let Ok(guessed) = guessed(&bytes) else { continue };
        let Choices { dialect, layout, .. } = guessed.choices;
        for separator in separators {
            let (case, dialect) = (format!("{name} by {separator:?}"), Dialect { separator, ..dialect });
            let settings = all_set(dialect, layout);
            match guess_columns(Sample { bytes: &bytes, whole: true }, dialect, layout) {
                Ok(mut corrected) => {
                    clean_names(&mut corrected.choices.columns, misleads);
                    let (found, ..) = same(&case, &bytes, &settings, &corrected.choices);
                    assert!(
                        found.notes.iter().all(|note| note.place != TABLE),
                        "{case}: a guess of what is set: {:?}",
                        found.notes
                    );
                    tables += 1;
                }
                Err(error) => same_refusal(&case, &bytes, &settings, &error),
            }
        }
    }
    assert!(tables > 40, "only {tables} tables");
}

#[test]
fn a_corrected_column_gives_the_corrected_table() {
    for (name, bytes) in corpus() {
        let Ok(guessed) = guessed(&bytes) else { continue };
        let mut choices = guessed.choices;
        let first = choices.columns[0].name.clone();
        assert!(choices.columns.iter().all(|column| column.role != Role::ErrorOf(first.clone())), "{name}");
        choices.columns[0] = ColumnChoice {
            name: "first".into(),
            unit: String::new(),
            kind: Kind::Text,
            role: Role::Label,
            kept: true,
        };
        let correction = CsvColumnOwned {
            name: Some("first".into()),
            unit: Some(String::new()),
            kind: Some(CsvKind::Text),
            role: Some(CsvRoleOwned::Label),
            ..column(1)
        };
        same(&name, &bytes, &with_columns(vec![correction]), &choices);
    }
}

#[test]
fn an_error_follows_the_corrections_of_its_column() {
    let roles = |settings: CsvSettingsOwned| {
        let (found, ..) = read(GAINS, &settings);
        columns_of(&found)
            .iter()
            .map(|column| (column.name.clone(), column.unit.clone(), column.role))
            .collect::<Vec<_>>()
    };
    let row = |name: &str, unit: &str, role| (name.to_owned(), unit.to_owned(), role);
    let (set, measured, label) = (SentRole::Independent, SentRole::Measured, SentRole::Label);

    let renamed = CsvColumnOwned {
        name: Some("amplification".into()),
        unit: Some("dB".into()),
        ..column(2)
    };
    assert_eq!(
        roles(with_columns(vec![renamed])),
        [
            row("f", "", set),
            row("amplification", "dB", measured),
            row("gain_err", "dB", SentRole::ErrorOf(1)),
            row("note", "", label)
        ]
    );
    let left_out = CsvColumnOwned { kept: Some(false), ..column(2) };
    assert_eq!(
        roles(with_columns(vec![left_out])),
        [row("f", "", set), row("gain_err", "", measured), row("note", "", label)]
    );
    // the places are those among the columns kept
    let left_out = CsvColumnOwned { kept: Some(false), ..column(1) };
    assert_eq!(
        roles(with_columns(vec![left_out])),
        [
            row("gain", "", measured),
            row("gain_err", "", SentRole::ErrorOf(0)),
            row("note", "", label)
        ]
    );
    // by the name it is given in the same settings
    let renamed = CsvColumnOwned { name: Some("frequency".into()), ..column(1) };
    let error = CsvColumnOwned {
        role: Some(CsvRoleOwned::ErrorOf("frequency".into())),
        ..column(3)
    };
    assert_eq!(roles(with_columns(vec![error, renamed]))[2], row("gain_err", "", SentRole::ErrorOf(0)));
}

#[test]
fn a_setting_that_cannot_be_used_is_named() {
    let none = CsvSettingsOwned::default;
    let line = |at| Some(CsvLine::At(LineNumber::try_new(at).expect("counted from 1")));
    let text = |text: &str| Some(text.to_owned());
    let error_of = |at, of: &str| CsvColumnOwned { role: Some(CsvRoleOwned::ErrorOf(of.into())), ..column(at) };
    let left_out = |at| CsvColumnOwned { kept: Some(false), ..column(at) };
    let cases = [
        ("encoding", CsvSettingsOwned { encoding: Some(CsvEncoding::Unknown(9)), ..none() }),
        ("separator", CsvSettingsOwned { separator: Some(CsvSeparator::Unknown(9)), ..none() }),
        ("quote", CsvSettingsOwned { quote: Some(CsvQuote::Unknown(9)), ..none() }),
        ("decimal", CsvSettingsOwned { decimal: Some(CsvDecimal::Unknown(9)), ..none() }),
        (
            "decimal",
            CsvSettingsOwned {
                decimal: Some(CsvDecimal::Comma),
                separator: Some(CsvSeparator::Comma),
                ..none()
            },
        ),
        ("grouping", CsvSettingsOwned { grouping: text("ab"), ..none() }),
        ("grouping", CsvSettingsOwned { grouping: text("."), decimal: Some(CsvDecimal::Point), ..none() }),
        ("comment", CsvSettingsOwned { comment: text("//"), ..none() }),
        ("comment", CsvSettingsOwned { comment: text("é"), ..none() }),
        (
            "head",
            CsvSettingsOwned {
                head: line(3),
                first: Some(LineNumber::try_new(2).expect("counted from 1")),
                ..none()
            },
        ),
        (
            "units",
            CsvSettingsOwned {
                units: line(3),
                first: Some(LineNumber::try_new(2).expect("counted from 1")),
                ..none()
            },
        ),
        (
            "first",
            CsvSettingsOwned {
                head: Some(CsvLine::Absent),
                first: Some(LineNumber::try_new(99).expect("counted from 1")),
                ..none()
            },
        ),
        ("utc_offset", CsvSettingsOwned { utc_offset: Some(UtcOffset::new(-1560)), ..none() }),
        ("columns", with_columns(vec![column(1), column(1)])),
        ("columns", with_columns(vec![CsvColumnOwned { kind: Some(CsvKind::Unknown(9)), ..column(1) }])),
        ("columns", with_columns(vec![CsvColumnOwned { name: text("f"), ..column(2) }])),
        ("columns", with_columns((1..=4).map(left_out).collect())),
        ("columns[1].column", with_columns(vec![column(4), column(5)])),
        ("columns[0].name", with_columns(vec![CsvColumnOwned { name: text(" "), ..column(1) }])),
        ("columns[0].name", with_columns(vec![CsvColumnOwned { name: text("a\u{202e}b"), ..column(1) }])),
        ("columns[0].unit", with_columns(vec![CsvColumnOwned { unit: Some("V".repeat(65)), ..column(1) }])),
        ("columns[0].role", with_columns(vec![error_of(3, "nothing")])),
        ("columns[0].role", with_columns(vec![error_of(3, "gain_err")])),
        ("columns[0].role", with_columns(vec![error_of(3, "note")])),
        ("columns[1].role", with_columns(vec![left_out(1), error_of(3, "f")])),
        ("columns[0].role", with_columns(vec![error_of(3, "f"), error_of(1, "gain")])),
        ("columns[0].role", with_columns(vec![CsvColumnOwned { unit: text("V"), ..error_of(3, "gain") }])),
    ];
    for (named, settings) in cases {
        let refused = taken(GAINS.as_bytes(), &settings).err().unwrap_or_else(|| panic!("{named}: taken: {settings:?}"));
        let JobErrorOwned::Setting { group, field, reason } = refused else {
            panic!("{named}: refused, but not as a setting: {refused:?}");
        };
        assert_eq!((group.as_str(), field.as_str()), ("tech.vhrd.scopewright-readers.csv", named), "{reason}");
        assert!(reason.ends_with('.'), "{named}: no sentence: {reason}");
    }
}

#[test]
fn a_clock_that_is_set_moves_the_dates_without_a_zone() {
    let text = "at,v\n2026-12-25 15:03:05,1\n2026-12-25 15:03:05Z,2\n";
    let mut choices = guessed(text.as_bytes()).expect("a table").choices;
    let (.., rest) = same("no clock", text.as_bytes(), &CsvSettingsOwned::default(), &choices);
    let zone = |rest: &RestOwned| rest.notes.iter().find(|note| note.text.contains("no zone")).cloned().expect("a note");
    assert_eq!(zone(&rest).level, NoteLevel::Doubtful);

    choices.utc_offset = Some(UtcOffset::new(60));
    let settings = CsvSettingsOwned { utc_offset: choices.utc_offset, ..CsvSettingsOwned::default() };
    let (_, blocks, rest) = same("a clock", text.as_bytes(), &settings, &choices);
    assert_eq!((zone(&rest).level, zone(&rest).text.contains("60 min")), (NoteLevel::Told, true));
    let dates = &cells_of(2, &blocks)[0];
    let nanos = |at: usize| dates[at].parse::<i64>().expect("a date");
    assert_eq!(nanos(1) - nanos(0), 3_600_000_000_000);
}

#[test]
fn a_name_is_shown_as_text_from_outside() {
    let (found, ..) = read("a\u{202e}b,a b\n1,2\n2,3\n", &CsvSettingsOwned::default());
    let names: Vec<_> = columns_of(&found).iter().map(|column| column.name.as_str()).collect();
    assert_eq!(names, ["a b 2", "a b"]);
    assert_eq!(found.parts[0].name, "bench 3");
}

#[test]
fn what_no_row_will_have_is_told_as_left_out() {
    let (found, ..) = read("# made by a bench\nrun 7\na,b\n1,2\n3,4\n", &CsvSettingsOwned::default());
    let left_out: Vec<_> = found.left_out.iter().map(|left| left.text.as_str()).collect();
    assert_eq!(left_out.len(), 2, "{left_out:?}");
    assert!(left_out[0].contains("line 4"), "{left_out:?}");
    assert!(left_out[1].contains("'#'"), "{left_out:?}");
    assert!(read("a,b\n1,2\n", &CsvSettingsOwned::default()).0.left_out.is_empty());
}

#[test]
fn a_table_of_many_columns_tells_as_much_as_fits() {
    let row = |cell: &dyn Fn(usize) -> String| (0..4000).map(cell).collect::<Vec<_>>().join(",");
    let text = format!("{}\n{}\n{}\n", row(&|at| format!("c{at}")), row(&|_| "1".into()), row(&|_| "2".into()));
    let (found, blocks, _) = read(&text, &CsvSettingsOwned::default());
    assert_eq!(columns_of(&found).len(), 4000);
    assert_eq!(cells_of(4000, &blocks)[3999], ["1", "2"]);
    // a kind and a role each, 512 of them told
    let last = found.notes.last().expect("a note");
    assert!(last.text.starts_with("7488 more guesses"), "{}", last.text);
    assert_eq!(last.place, TABLE);
}

/// A file that writes down what is asked of it.
struct Asked<'a> {
    bytes: &'a [u8],
    asked: Vec<(u64, u32)>,
}

impl ByteSource for Asked<'_> {
    fn bytes(&mut self, at: u64, len: u32) -> Result<Vec<u8>, OwnError> {
        self.asked.push((at, len));
        self.bytes.bytes(at, len)
    }
}

/// Reads `bytes`: the cells, what was asked of the file, and how much was done at each step, in millionths.
fn watched(bytes: &[u8], width: usize) -> (Vec<Vec<String>>, Vec<(u64, u32)>, Vec<u32>) {
    let (module, info, cx) = (built_in(), info(), CallContext::local());
    let request = RequestOwned {
        reader: info.id.clone(),
        file: FileInfoOwned { name: "long.csv".into(), size: bytes.len() as u64 },
        settings: sent(&CsvSettingsOwned::default()),
    };
    let mut file = Asked { bytes, asked: vec![] };
    let done = RefCell::new(Vec::new());
    let pace = |progress: Progress| {
        done.borrow_mut().extend(progress.done.map(|done| done.value));
        ControlFlow::<()>::Continue(())
    };
    let mut blocks = Vec::new();
    block_on(async {
        let mut opening = Opening::new(&module, &cx, &info, request).await?;
        opening.found(&mut file, &pace).await?;
        let mut sink = |block| {
            blocks.push(block);
            Ok::<(), OwnError>(())
        };
        let wanted = WantedOwned { parts: vec![0], ..WantedOwned::default() };
        opening.read(wanted).await?.run(&mut file, &mut sink, &mut NoRecordings, &pace).await
    })
    .expect("read");
    (cells_of(width, &blocks), file.asked, done.into_inner())
}

#[test]
fn a_long_text_is_read_in_order_in_bounded_pieces() {
    const ROWS: usize = 200_000;
    let mut text = "n,v\n".to_owned();
    for row in 0..ROWS {
        // far behind the lines a guess looks at
        let cell = if row == 150_000 {
            "bad".to_owned()
        } else {
            format!("{}.5", row % 7)
        };
        text.push_str(&format!("{row},{cell}\n"));
    }
    let bytes = text.as_bytes();
    let choices = guessed(&bytes[..1000]).expect("a table").choices;
    let (cells, asked, done) = watched(bytes, 2);
    assert_eq!(cells, directly(bytes, &choices, 65_536).expect("read").0);
    assert_eq!((cells[0].len(), cells[1][150_000].as_str()), (ROWS, "NaN"));

    let (sample, pieces) = asked.split_first().expect("the file is asked");
    assert_eq!(*sample, (0, 1 << 20));
    let mut at = 0;
    for (from, len) in pieces {
        assert_eq!(*from, at, "not in order");
        assert!(*len <= 256 << 10, "a piece of {len} bytes");
        at += u64::from(*len);
    }
    assert_eq!(at, bytes.len() as u64);
    assert!(done.is_sorted(), "{done:?}");
    assert_eq!(done.last(), Some(&1_000_000));
    assert!(done.iter().any(|done| *done < 500_000), "{done:?}");

    let (.., rest) = read(&text, &CsvSettingsOwned::default());
    assert!(rest.notes.iter().any(|note| note.text == "Line 150002: \"bad\" is no number."), "{rest:?}");
}

#[test]
fn a_row_with_more_text_than_a_block_is_refused_with_its_number() {
    let long = "n".repeat(LINE_BYTES_MAX - 2);
    let text = format!("note,x\nshort,0\n{long},1");
    let refused = taken(text.as_bytes(), &CsvSettingsOwned::default()).expect_err("too large");
    let JobErrorOwned::TooLarge { reason } = refused else {
        panic!("refused for another reason: {refused:?}");
    };
    assert!(reason.starts_with("Row 2 "), "{reason}");
    // the way out it names
    let settings = with_columns(vec![CsvColumnOwned { kept: Some(false), ..column(1) }]);
    let (_, blocks, _) = read(&text, &settings);
    assert_eq!(cells_of(1, &blocks), [["0", "1"]]);
}

#[test]
fn a_quote_that_nothing_closes_has_a_way_out() {
    let text = "a,b\n1,2\n\"3,4\n5,6\n";
    let refused = taken(text.as_bytes(), &CsvSettingsOwned::default()).expect_err("an open quote").to_string();
    assert!(refused.contains("never closed") && refused.contains("choose no quotes"), "{refused}");
    let settings = CsvSettingsOwned { quote: Some(CsvQuote::Off), ..CsvSettingsOwned::default() };
    let (found, blocks, _) = read(text, &settings);
    assert_eq!(cells_of(columns_of(&found).len(), &blocks)[1], ["2", "4", "6"]);
}

/// What the reader says of a file with these first bytes.
fn known(name: &str, head: &[u8], size: u64) -> (Sure, String) {
    let module = built_in();
    let readers = module.readers().readers;
    let place = readers.iter().position(|reader| reader.id == "csv").expect("the reader");
    let file = FileHeadOwned {
        file: FileInfoOwned { name: name.to_owned(), size },
        head: head.to_vec(),
    };
    let guesses = block_on(recognise(&module, &CallContext::local(), &readers, &file)).expect("an answer");
    let guess = guesses.into_iter().find(|guess| usize::from(guess.reader) == place).expect("a word on every file");
    (guess.sure, guess.reason)
}

#[test]
fn a_text_is_perhaps_a_table_whatever_its_name() {
    for name in ["a.csv", "a.bin", "a"] {
        let (sure, reason) = known(name, b"a,b\n1,2\n3,4\n", 12);
        assert_eq!(sure, Sure::Perhaps, "{name}: {reason}");
        assert!(reason.contains("2 columns: 2 cells in each of 3 lines"), "{name}: {reason}");
    }
    // the first bytes of a longer file, and a text that other settings may read
    let mut longer = b"a,b\n".to_vec();
    longer.extend(b"1,23\n".repeat(HEAD_BYTES_MAX));
    let head = &longer[..HEAD_BYTES_MAX];
    assert!(!head.ends_with(b"\n"), "the first bytes end within a line");
    assert_eq!(known("a.csv", head, longer.len() as u64).0, Sure::Perhaps);
    let (sure, reason) = known("a.csv", b"a,b\n\"3,4\n", 9);
    assert_eq!(sure, Sure::Perhaps, "{reason}");
    assert!(reason.contains("never closed"), "{reason}");
}

#[test]
fn a_binary_file_is_none_with_the_reason() {
    let signs: [(&[u8], &str); 8] = [
        (b"\x89PNG\r\n\x1a\n", "PNG"),
        (b"PK\x03\x04\x14\0", "ZIP"),
        (b"%PDF-1.7\n1,2\n", "PDF"),
        (b"\x1f\x8b\x08", "gzip"),
        (b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1", "office"),
        (b"SQLite format 3\0", "SQLite"),
        (b"\x89HDF\r\n\x1a\n", "HDF5"),
        (b"MATLAB 5.0 MAT-file, a,b\n1,2\n", "MATLAB"),
    ];
    for (head, what) in signs {
        let (sure, reason) = known("a.csv", head, head.len() as u64);
        assert_eq!(sure, Sure::No, "{what}: {reason}");
        assert!(reason.contains(what), "{what}: {reason}");
    }
    // without a sign, by its characters
    let controls: Vec<u8> = (1..=8).cycle().take(400).collect();
    let (sure, reason) = known("a.csv", &controls, 400);
    assert_eq!((sure, reason.contains("is no")), (Sure::No, true), "{reason}");
    let (sure, reason) = known("a.csv", b"", 0);
    assert_eq!((sure, reason.as_str()), (Sure::No, "The file has no values."));
}
