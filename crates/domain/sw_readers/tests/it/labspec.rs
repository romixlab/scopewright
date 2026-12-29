//! The reader of LabSpec files, as the app has it.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod made;

use eventfull_reader_module::Module;
use eventfull_reader_module::api::{FileHeadOwned, FileInfoOwned, FoundOwned, PartShapeOwned, ReaderInfoOwned, RestOwned, Sure};
use eventfull_reader_module::tables::{BlockOwned, ConditionValueOwned, JobErrorOwned, NoteLevel, Role, Stored, ValuesOwned};
use eventfull_table_host::{RunError, recognise};
use eventfull_table_testkit::{Sample, check_readers, read_all};
use futures_lite::future::block_on;
use made::{Cells, Made, UNKNOWN_BODY, settings, table};
use sw_import_labspec::{CodePage, FILE_MAX, read};
use sw_readers::{LabspecSettings, TextCodePage};
use wire_weaver::CallContext;

type Read = (FoundOwned, Vec<BlockOwned>, RestOwned);

fn module() -> Module {
    sw_readers::labspec_alone()
}

fn info() -> ReaderInfoOwned {
    module().readers().readers.remove(0)
}

fn taken(bytes: &[u8], cyrillic: bool) -> Result<Read, RunError> {
    read_all(&module(), &info(), "a.ngs", bytes, settings(Some(cyrillic)))
}

/// The file of the name `file`, its spectrum called `name`, read with the code page left to the reader.
fn left_open(file: &str, name: &'static [u8]) -> FoundOwned {
    let made = Made { name, ..Made::new(Vec::new()) };
    let read = read_all(&module(), &info(), file, &made.bytes(), settings(None));
    read.expect("a file that is read").0
}

fn whole(made: &Made) -> Read {
    taken(&made.bytes(), false).expect("a file that is read")
}

fn refusal(bytes: &[u8]) -> JobErrorOwned {
    match taken(bytes, false) {
        Err(RunError::Module(error)) => error,
        other => panic!("not refused: {other:?}"),
    }
}

fn guesses(name: &str, bytes: &[u8]) -> Vec<(Sure, String)> {
    let module = module();
    let readers = module.readers().readers;
    let file = FileInfoOwned { name: name.to_owned(), size: bytes.len() as u64 };
    let head = FileHeadOwned { file, head: bytes.to_vec() };
    let guesses = block_on(recognise(&module, &CallContext::local(), &readers, &head)).expect("an answer");
    guesses.into_iter().map(|guess| (guess.sure, guess.reason)).collect()
}

#[test]
fn the_reader_keeps_the_contract() {
    let file = Made::full().bytes();
    check_readers(&module(), &[Sample { reader: "labspec-ngs", name: "a.ngs", bytes: &file }], &[]);
}

#[test]
fn a_file_is_known_by_its_first_bytes_whatever_its_name() {
    assert_eq!(info().signatures[0].bytes, b"NGSNextGen");
    for name in ["a.ngs", "a.bin", "a"] {
        let found = guesses(name, &Made::full().bytes());
        assert_eq!(found.len(), 1, "{name}");
        assert_eq!(found[0].0, Sure::Sure, "{name}");
        assert!(found[0].1.contains("LabSpec"), "{}", found[0].1);
    }
    assert!(guesses("a.ngs", b"Raman shift\tIntensity\n").is_empty());
}

#[test]
fn a_version_it_does_not_read_is_no_with_a_reason() {
    let mut made = Made::full();
    made.version = [2, 0];
    let found = guesses("a.ngs", &made.bytes());
    assert_eq!(found[0].0, Sure::No);
    assert!(found[0].1.contains("version 2.0"), "{}", found[0].1);
    assert_eq!(guesses("a.ngs", b"NGSNextGen\x01")[0].0, Sure::No);
}

#[test]
fn the_curve_is_a_table_with_the_types_of_the_file() {
    let (found, blocks, _) = whole(&Made::full());
    assert_eq!(found.parts.len(), 1);
    assert_eq!(found.parts[0].name, "demo");
    let PartShapeOwned::Table { columns, rows } = &found.parts[0].shape else {
        panic!("a table: {found:?}");
    };
    assert_eq!(*rows, Some(5));
    let shown: Vec<_> = columns.iter().map(|c| (c.name.as_str(), c.unit.as_str(), c.role)).collect();
    assert_eq!(shown, [("Spectr", "1/cm", Role::Independent), ("Intens", "Cnt", Role::Measured)]);
    let stored = |c: &eventfull_reader_module::tables::ColumnOwned| {
        matches!(c.kind, eventfull_reader_module::tables::KindOwned::Number { stored: Stored::F32 })
    };
    assert!(columns.iter().all(stored));
    let bits = |at: usize| match &blocks[0].columns[at].values {
        ValuesOwned::F32(values) => values.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        other => panic!("not 32-bit numbers: {other:?}"),
    };
    let expected = |values: &[f32]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(0), expected(&[100.0, 125.0, 150.0, 175.0, 200.0]));
    assert_eq!(bits(1), expected(&[1.0, 2.5, f32::NAN, 3.0, -0.5]));
}

#[test]
fn the_acquisition_is_conditions_with_their_units() {
    let (found, _, _) = whole(&Made::full());
    let conditions = &found.parts[0].conditions;
    let says = |name: &str| conditions.iter().find(|c| c.name == name).map(|c| c.value.clone());
    let number = |value, unit: &str| Some(ConditionValueOwned::Number { value, unit: unit.to_owned() });
    let text = |text: &str| Some(ConditionValueOwned::Text(text.to_owned()));
    assert_eq!(says("Laser"), number(532.0, "nm"));
    assert_eq!(says("Exposition"), number(2.5, "sec"));
    assert_eq!(says("Humidity"), number(40.0, "%"));
    assert_eq!(says("Filter"), text("D 1"));
    assert_eq!(says("Description"), text("a test at 20 °C"));
    assert_eq!(says("Operator"), None, "nothing was filled in");
}

#[test]
fn the_history_and_further_texts_are_notes() {
    let (found, _, _) = whole(&Made::full());
    let notes: Vec<&str> = found.notes.iter().map(|note| note.text.as_str()).collect();
    for says in [
        "History, 13 Sep 2020 12:26:40 UTC: Acquired.",
        "History, 13 Sep 2020 12:27:40 UTC: Baseline:Auto with Type=Polynom, Degree=2.",
        "Table \"Extra\", column \"Remark\": a: hello",
    ] {
        assert!(notes.contains(&says), "{says}: {notes:?}");
    }
    assert!(notes[0].contains("0 places"), "{}", notes[0]);
    assert_eq!(found.notes[0].level, NoteLevel::Told);
}

#[test]
fn a_unit_of_a_field_that_is_no_number_is_told() {
    let rows: [&[u8]; 3] = [b"Exposition", b"Laser", b"Hole"];
    let values: [&[u8]; 3] = [b"0,5", b"532", b""];
    let units: [&[u8]; 3] = [b"sec", b"nm", b"um"];
    let acq = table(b"Acq", &rows, &[(b"Value", Cells::Texts(0, &values)), (b"Unit", Cells::Texts(0, &units))]);
    let (found, _, _) = whole(&Made::new(vec![acq]));
    let told: Vec<_> = found
        .notes
        .iter()
        .filter(|note| note.text.starts_with("The field"))
        .map(|note| note.text.as_str())
        .collect();
    assert_eq!(
        told,
        ["The field \"Exposition\" is \"0,5\", which is not read as a number. Its unit in the file is \"sec\"."]
    );
}

#[test]
fn of_columns_of_one_name_the_later_ones_are_notes() {
    let rows: [&[u8]; 1] = [b"Laser"];
    let (first, second): ([&[u8]; 1], [&[u8]; 1]) = ([b"532"], [b"633"]);
    let twice = [(&b"Value"[..], Cells::Texts(0, &first)), (&b"Value"[..], Cells::Texts(0, &second))];
    let (found, _, _) = whole(&Made::new(vec![table(b"Acq", &rows, &twice)]));
    assert_eq!(found.parts[0].conditions.len(), 1);
    let says = "Table \"Acq\", column \"Value\": Laser: 633";
    assert!(found.notes.iter().any(|note| note.text == says), "{:?}", found.notes);

    // the first holds times, so no field is read
    let times = [(&b"Value"[..], Cells::Times(&[60])), (&b"Value"[..], Cells::Texts(0, &second))];
    let (found, _, _) = whole(&Made::new(vec![table(b"Acq", &rows, &times)]));
    assert!(found.parts[0].conditions.is_empty(), "{found:?}");
    assert!(found.notes.iter().any(|note| note.text == says), "{:?}", found.notes);
}

#[test]
fn settings_with_more_text_than_an_answer_holds_are_refused() {
    let names: Vec<String> = (0..3500).map(|row| format!("{row:0250}")).collect();
    let rows: Vec<&[u8]> = names.iter().map(String::as_bytes).collect();
    // a letter of two bytes as UTF-8
    let value = [0xe9; 254];
    let values = vec![&value[..]; rows.len()];
    let acq = table(b"Acq", &rows, &[(b"Value", Cells::Texts(0, &values))]);
    let refused = refusal(&Made::new(vec![acq]).bytes());
    assert!(matches!(refused, JobErrorOwned::TooLarge { .. }), "{refused:?}");
}

#[test]
fn what_is_not_known_is_left_out_with_its_place() {
    let file = Made::full().bytes();
    let (found, _, _) = taken(&file, false).expect("a file that is read");
    let body = file.windows(UNKNOWN_BODY.len()).position(|w| w == UNKNOWN_BODY).expect("the body");
    let block = found.left_out.iter().find(|one| one.text.contains("class \"Baseline\"")).expect("the block");
    let at = block.at.expect("its place");
    assert_eq!((at.at, at.len), (body as u64, 5));
    let numbers: Vec<u64> = found
        .left_out
        .iter()
        .filter(|one| one.text.contains("bytes of"))
        .map(|one| one.at.expect("their place").len)
        .collect();
    assert_eq!(numbers, [4, 4, 8, 8]);
    assert!(found.left_out.iter().any(|one| one.text.contains("column \"When\"")));
}

#[test]
fn the_code_page_is_a_setting_and_the_note_counts_what_depends_on_it() {
    let mut made = Made::new(Vec::new());
    made.name = b"\xcf\xf0\xee\xe1\xe0 5\xb5";
    let file = made.bytes();
    // the letters speak for the first, and against the second
    for (cyrillic, name, level) in [(true, "Проба 5µ", NoteLevel::Told), (false, "Ïðîáà 5µ", NoteLevel::Doubtful)] {
        let (found, _, _) = taken(&file, cyrillic).expect("a file that is read");
        assert_eq!(found.parts[0].name, name);
        assert!(found.notes[0].text.contains("5 places"), "{}", found.notes[0].text);
        assert_eq!(found.notes[0].level, level);
        assert!(found.notes[0].text.contains("in Windows-1251, such as \"Проба\"."), "{}", found.notes[0].text);
    }
}

#[test]
fn left_open_the_code_page_is_the_one_whose_letters_make_words() {
    assert_eq!(LabspecSettings::default().code_page, TextCodePage::Automatic, "nobody has to choose first");
    for (bytes, name, used, example) in [
        (&b"\xc1\xe5\xe7-\xf2"[..], "Без-т", "Windows-1251", "Без"),
        (b"Pr\xfcfung 3", "Prüfung 3", "Windows-1252", "Prüfung"),
    ] {
        let found = left_open("a.ngs", bytes);
        assert_eq!(found.parts[0].name, name);
        let note = &found.notes[0];
        assert_eq!(note.level, NoteLevel::Told, "{}", note.text);
        assert!(note.text.starts_with(&format!("The texts were read as {used}")), "{}", note.text);
        assert!(note.text.ends_with(&format!("make words in {used}, such as \"{example}\".")), "{}", note.text);
    }
}

#[test]
fn letters_too_few_to_tell_stay_in_the_default_code_page_and_warn() {
    let found = left_open("a.ngs", b"\xed\xec 5");
    assert_eq!(found.parts[0].name, "íì 5");
    let note = &found.notes[0];
    assert_eq!(note.level, NoteLevel::Doubtful);
    assert!(note.text.contains("read as Windows-1252") && note.text.contains("2 places"), "{}", note.text);
    assert!(note.text.contains("Too few letters"), "{}", note.text);
}

#[test]
fn the_name_of_the_file_tells_the_code_page_of_short_texts() {
    let found = left_open("Проба.ngs", b"\xed\xec 5");
    assert_eq!(found.parts[0].name, "нм 5");
    assert_eq!(found.notes[0].level, NoteLevel::Told);
    // of a file whose texts do not depend on it nothing is said to be told by its name
    let found = left_open("Проба.ngs", b"plain");
    assert!(!found.notes[0].text.contains("such as"), "{}", found.notes[0].text);
}

#[test]
fn a_long_history_says_how_many_steps_are_not_listed() {
    let rows = vec![&b""[..]; 600];
    let operations = vec![&b"Step"[..]; 600];
    let hist = table(b"Hist", &rows, &[(b"Operation", Cells::Texts(0, &operations))]);
    let (found, _, _) = whole(&Made::new(vec![hist]));
    let steps = found.notes.iter().filter(|note| note.text.starts_with("History, ")).count();
    assert_eq!(steps, 500);
    assert!(found.notes.iter().any(|note| note.text == "100 further steps of the history are not listed."));
}

/// The words are those of the parser.
#[test]
fn maps_and_long_curves_are_refused_as_the_parser_says() {
    let mut map = Made::full();
    map.axes.push(b"Y");
    let mut long = Made::full();
    long.points = 16_384;
    let mut newer = Made::full();
    newer.version = [2, 0];
    for made in [map, long, newer] {
        let file = made.bytes();
        let cause = read(&file, CodePage::Windows1252).expect_err("a file to refuse").to_string();
        let error = refusal(&file);
        assert!(matches!(error, JobErrorOwned::Unfit { .. }), "{error:?}");
        assert_eq!(error.to_string(), cause);
    }
}

#[test]
fn two_fields_of_one_name_are_refused_as_the_table_says() {
    let mut made = Made::new(Vec::new());
    made.axes = vec![b"Intens", b"Intens"];
    let file = made.bytes();
    let spectrum = read(&file, CodePage::Windows1252).expect("a spectrum");
    let cause = spectrum.table().expect_err("two of one name").to_string();
    assert_eq!(refusal(&file).to_string(), cause);

    let rows: [&[u8]; 2] = [b"Laser", b"Laser"];
    let values: [&[u8]; 2] = [b"532", b"633"];
    let twice = table(b"Acq", &rows, &[(b"Value", Cells::Texts(0, &values))]);
    let error = refusal(&Made::new(vec![twice]).bytes());
    assert!(error.to_string().contains("two are named \"Laser\""), "{error}");
}

#[test]
fn a_file_above_the_limit_is_not_read() {
    let mut file = Made::full().bytes();
    file.resize(usize::try_from(FILE_MAX.get()).expect("a size") + 1, 0);
    assert!(matches!(refusal(&file), JobErrorOwned::TooLarge { .. }));
}
