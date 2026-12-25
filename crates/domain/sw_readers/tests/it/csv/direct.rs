//! What the reader gives beside what `sw_import_csv` gives, read directly, and the texts both read.

use std::collections::BTreeMap;
use std::path::Path;

use eventfull_reader_module::api::{FoundOwned, PartShapeOwned, ReaderInfoOwned, RestOwned};
use eventfull_reader_module::module_api::{GroupValueOwned, misleads};
use eventfull_reader_module::tables::{
    BlockOwned, ColumnOwned, JobErrorOwned, KindOwned, NoteLevel, Place, Role as SentRole, Stored, ValuesOwned,
};
use eventfull_reader_module::value;
use eventfull_table_host::RunError;
use eventfull_table_testkit::read_all;
use sw_import_csv::{
    Block, Cells, Choices, ColumnChoice, CsvError, Decimal, Dialect, Encoding, Guessed, Kind, Layout, LineNumber, Quote, Reader, Report,
    Role, Sample, Separator, clean_names, guess,
};
use sw_readers::{CsvDecimal, CsvEncoding, CsvLine, CsvQuote, CsvSeparator, CsvSettingsOwned, built_in};

pub type Read = (FoundOwned, Vec<BlockOwned>, RestOwned);

pub fn info() -> ReaderInfoOwned {
    let readers = built_in().readers().readers;
    readers.into_iter().find(|reader| reader.id == "csv").expect("the reader")
}

pub fn sent(settings: &CsvSettingsOwned) -> Vec<GroupValueOwned> {
    vec![value(settings).expect("the settings as bytes")]
}

pub fn taken(bytes: &[u8], settings: &CsvSettingsOwned) -> Result<Read, JobErrorOwned> {
    match read_all(&built_in(), &info(), "bench 3.csv", bytes, sent(settings)) {
        Ok(read) => Ok(read),
        Err(RunError::Module(error)) => Err(error),
        Err(other) => panic!("the reader is faulty: {other:?}"),
    }
}

pub fn read(text: &str, settings: &CsvSettingsOwned) -> Read {
    taken(text.as_bytes(), settings).expect("a table")
}

/// The columns of what was found.
pub fn columns_of(found: &FoundOwned) -> &[ColumnOwned] {
    let [part] = found.parts.as_slice() else {
        panic!("one table: {found:?}");
    };
    let PartShapeOwned::Table { columns, rows: None } = &part.shape else {
        panic!("a table of rows nobody counted: {found:?}");
    };
    columns
}

/// The cells of each column as text: `NaN` for a missing number, `none` for another missing cell.
pub fn cells_of(width: usize, blocks: &[BlockOwned]) -> Vec<Vec<String>> {
    let mut columns = vec![Vec::new(); width];
    for block in blocks {
        assert_eq!(block.columns.len(), width);
        for (all, cells) in columns.iter_mut().zip(&block.columns) {
            let is_missing = |at: usize| cells.missing.get(at) == Some(&true);
            match &cells.values {
                ValuesOwned::F64(numbers) => all.extend(numbers.iter().map(f64::to_string)),
                ValuesOwned::Dates(dates) => {
                    all.extend(
                        dates
                            .iter()
                            .enumerate()
                            .map(|(at, date)| if is_missing(at) { "none".into() } else { date.to_string() }),
                    );
                }
                ValuesOwned::Texts { ends, .. } => {
                    all.extend((0..ends.len()).map(|at| cells.text(at).unwrap_or("none").to_owned()));
                }
                other => panic!("cells of a type the reader does not give: {other:?}"),
            }
        }
    }
    columns
}

/// Reads `bytes` in pieces of `piece` with `sw_import_csv` alone.
pub fn directly(bytes: &[u8], choices: &Choices, piece: usize) -> Result<(Vec<Vec<String>>, Report), CsvError> {
    let mut columns = vec![Vec::new(); choices.columns.iter().filter(|column| column.kept).count()];
    let mut add = |block: Block| {
        for (all, cells) in columns.iter_mut().zip(&block.columns) {
            match cells {
                Cells::Numbers(numbers) => all.extend(numbers.iter().map(f64::to_string)),
                Cells::Dates(dates) => all.extend(dates.iter().map(|date| date.map_or("none".into(), |date| date.raw().to_string()))),
                Cells::Texts(texts) => all.extend(texts.iter().map(|text| text.clone().unwrap_or("none".into()))),
            }
        }
    };
    let mut reader = Reader::new(choices.clone())?;
    for piece in bytes.chunks(piece) {
        reader.read(piece, &mut add)?;
    }
    let (last, report) = reader.finish()?;
    last.into_iter().for_each(&mut add);
    Ok((columns, report))
}

/// The columns the table has under `choices`.
fn columns_under(choices: &Choices) -> Vec<ColumnOwned> {
    let kept: Vec<_> = choices.columns.iter().filter(|column| column.kept).collect();
    let column = |column: &&ColumnChoice| {
        let of = match &column.role {
            Role::ErrorOf(of) => Some(kept.iter().position(|other| other.name == *of).expect("a column kept")),
            _ => None,
        };
        let (kind, unit) = match column.kind {
            Kind::Number if column.unit.is_empty() => {
                (KindOwned::Number { stored: Stored::F64 }, of.map_or("", |of| kept[of].unit.as_str()))
            }
            Kind::Number => (KindOwned::Number { stored: Stored::F64 }, column.unit.as_str()),
            Kind::Date(_) => (KindOwned::Date, ""),
            Kind::Text => (KindOwned::Text, ""),
        };
        let role = match column.role {
            Role::Independent => SentRole::Independent,
            Role::Measured => SentRole::Measured,
            Role::Label => SentRole::Label,
            Role::ErrorOf(_) => SentRole::ErrorOf(u16::try_from(of.expect("found above")).expect("few columns")),
        };
        ColumnOwned { name: column.name.clone(), unit: unit.to_owned(), role, kind }
    };
    kept.iter().map(column).collect()
}

/// `rest` tells each number of `report`, and nothing that is not in it.
fn tells(case: &str, rest: &RestOwned, report: &Report) {
    let numbers = [
        (report.missing.get(), "no value: empty"),
        (report.refused.get(), "not fit what the column holds"),
        (report.short.get(), "fewer cells than the file has columns"),
        (report.without_zone.get(), "no zone"),
        (report.not_text.get(), "In a text"),
    ];
    for (count, words) in numbers {
        let told: Vec<_> = rest.notes.iter().filter(|note| note.text.contains(words)).collect();
        assert_eq!(told.len(), usize::from(count > 0), "{case}: {words}: {rest:?}");
        if let [note] = told.as_slice() {
            assert!(note.text.starts_with(&format!("{count} ")), "{case}: {count}, but {}", note.text);
        }
    }
    let cells: Vec<_> = rest.notes.iter().filter(|note| note.text.starts_with("Line ")).collect();
    assert_eq!(cells.len(), report.first_refused.len(), "{case}: {rest:?}");
    for (note, cell) in cells.iter().zip(&report.first_refused) {
        let begins = format!("Line {}: {:?} is no ", cell.line.get(), cell.text);
        assert!(note.text.starts_with(&begins), "{case}: {begins}, but {}", note.text);
        assert_eq!(note.level, NoteLevel::Doubtful, "{case}: {}", note.text);
        assert!(matches!(note.place, Place::Column(_)), "{case}: {note:?}");
    }
    assert_eq!(rest.left_out.len(), usize::from(report.long.get() > 0), "{case}: {rest:?}");
    for left in &rest.left_out {
        assert!(left.text.contains(&format!("of {} row", report.long.get())), "{case}: {}", left.text);
    }
}

/// The reader makes of `bytes` with `settings` what `sw_import_csv` makes of them with `choices`, in pieces of any size.
pub fn same(case: &str, bytes: &[u8], settings: &CsvSettingsOwned, choices: &Choices) -> Read {
    let whole = directly(bytes, choices, bytes.len().max(1)).unwrap_or_else(|e| panic!("{case}: not read directly: {e}"));
    let read = taken(bytes, settings).unwrap_or_else(|e| panic!("{case}: refused: {e}"));
    let columns = columns_under(choices);
    assert_eq!(columns_of(&read.0), columns, "{case}");
    assert_eq!(cells_of(columns.len(), &read.1), whole.0, "{case}");
    tells(case, &read.2, &whole.1);
    for piece in [1, 2, 3, 7, 64, 4096, 65_536] {
        assert_eq!(directly(bytes, choices, piece).as_ref(), Ok(&whole), "{case}: pieces of {piece}");
    }
    read
}

/// The reader refuses `bytes` for the reason `sw_import_csv` has.
pub fn same_refusal(case: &str, bytes: &[u8], settings: &CsvSettingsOwned, error: &CsvError) {
    let refused = taken(bytes, settings)
        .err()
        .unwrap_or_else(|| panic!("{case}: read, but directly it is refused: {error}"));
    let (told, why) = (refused.to_string().to_lowercase(), error.to_string().to_lowercase());
    assert!(told.starts_with(&why), "{case}: {why}, but {told}");
}

/// The texts of the fuzz corpus, without the two bytes that say how the fuzzer reads them.
pub fn corpus() -> BTreeMap<String, Vec<u8>> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../fuzz/corpus/csv");
    let files = std::fs::read_dir(&folder).expect("the corpus").map(|entry| {
        let path = entry.expect("a file of the corpus").path();
        let bytes = std::fs::read(&path).expect("a file of the corpus");
        let name = path.file_name().expect("a name").to_string_lossy().into_owned();
        (name, bytes[2..].to_vec())
    });
    let files: BTreeMap<_, _> = files.collect();
    assert!(files.len() > 10, "few files in {}", folder.display());
    files
}

/// The guess that `sw_import_csv` makes, with names that can be shown.
pub fn guessed(bytes: &[u8]) -> Result<Guessed, CsvError> {
    let mut guessed = guess(Sample { bytes, whole: true })?;
    clean_names(&mut guessed.choices.columns, misleads);
    Ok(guessed)
}

fn line_of(line: Option<LineNumber>) -> Option<CsvLine> {
    Some(line.map_or(CsvLine::Absent, CsvLine::At))
}

/// Settings that leave nothing of the text to guess.
pub fn all_set(dialect: Dialect, layout: Layout) -> CsvSettingsOwned {
    let text = |c: Option<char>| Some(c.map(String::from).unwrap_or_default());
    CsvSettingsOwned {
        encoding: Some(match dialect.encoding {
            Encoding::Utf8 => CsvEncoding::Utf8,
            Encoding::Utf16Le => CsvEncoding::Utf16Le,
            Encoding::Utf16Be => CsvEncoding::Utf16Be,
            Encoding::Windows1252 => CsvEncoding::Windows1252,
        }),
        separator: Some(match dialect.separator {
            Separator::Comma => CsvSeparator::Comma,
            Separator::Semicolon => CsvSeparator::Semicolon,
            Separator::Tab => CsvSeparator::Tab,
            Separator::Pipe => CsvSeparator::Pipe,
            Separator::Spaces => CsvSeparator::Spaces,
        }),
        quote: Some(match dialect.quote {
            Quote::Double => CsvQuote::Double,
            Quote::Single => CsvQuote::Single,
            Quote::Off => CsvQuote::Off,
        }),
        decimal: Some(match dialect.decimal {
            Decimal::Point => CsvDecimal::Point,
            Decimal::Comma => CsvDecimal::Comma,
        }),
        grouping: text(dialect.grouping),
        comment: text(dialect.comment),
        head: line_of(layout.head),
        units: line_of(layout.units),
        first: Some(layout.first),
        utc_offset: None,
        columns: vec![],
    }
}
