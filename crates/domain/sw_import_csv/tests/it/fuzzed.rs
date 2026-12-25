//! Any bytes as a file and as choices, for the fuzz target `csv`, the replay of its corpus and the other tests.
//!
//! The first two bytes say how the rest, the file, is cut and read: see [check].

use sw_import_csv::{
    BLOCK_CELLS_MAX, Block, Cells, Choices, CsvError, DateForm, Decimal, Dialect, Encoding, Kind, Quote, Reader, Report, Sample, Separator,
    guess, preview,
};

/// A column's cells as text: `NaN` for a missing number, `none` for another missing cell.
pub type Column = Vec<String>;

/// Everything read from a file, whatever blocks it came in; the rows before an error too.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    pub columns: Vec<Column>,
    pub end: Result<Report, CsvError>,
}

/// Reads the `pieces` of a file.
///
/// # Panics
///
/// When a block is empty, larger than a block may be, in the wrong place or has columns that differ in length.
pub fn read<'a>(pieces: impl IntoIterator<Item = &'a [u8]>, choices: &Choices) -> Table {
    let mut columns = vec![Vec::new(); choices.columns.iter().filter(|c| c.kept).count()];
    let mut rows = 0;
    let mut add = |block: Block| {
        assert!(!block.is_empty(), "an empty block");
        assert!(
            block.len() == 1 || block.len() * block.columns.len() <= BLOCK_CELLS_MAX,
            "a block of {} rows",
            block.len()
        );
        assert_eq!(block.first.get(), rows, "a block in the wrong place");
        rows += block.len() as u64;
        for (all, cells) in columns.iter_mut().zip(&block.columns) {
            let before = all.len();
            match cells {
                Cells::Numbers(numbers) => all.extend(numbers.iter().map(f64::to_string)),
                Cells::Dates(dates) => all.extend(dates.iter().map(|d| d.map_or("none".into(), |d| d.raw().to_string()))),
                Cells::Texts(texts) => all.extend(texts.iter().map(|t| t.clone().unwrap_or("none".into()))),
            }
            assert_eq!(all.len() - before, block.len(), "a column of another length");
        }
    };
    let mut reader = Reader::new(choices.clone()).expect("the choices were checked");
    let read = pieces.into_iter().try_for_each(|piece| reader.read(piece, &mut add));
    let end = read.and_then(|()| reader.finish()).map(|(last, report)| {
        last.into_iter().for_each(&mut add);
        report
    });
    if let Ok(report) = &end {
        assert_eq!(report.rows.get(), rows, "rows that no block has");
    }
    Table { columns, end }
}

/// Reads a file as the bits of `how` say: whether the sample is the whole file, and in pieces of 1 to 8 bytes. The
/// guess is corrected with the bits of `other`: encoding, separator, quote, decimal sign with its grouping.
///
/// # Panics
///
/// When a guess can't be read with, a guess and the reader disagree, or the pieces change what is read: what the fuzzer
/// looks for.
pub fn check(data: &[u8]) -> Option<Table> {
    let [how, other, file @ ..] = data else {
        return None;
    };
    let sample = Sample { bytes: file, whole: how & 1 == 0 };
    let mut choices = guess(sample).ok()?.choices;
    let guessed = read_alike(sample, &choices, usize::from(how >> 1 & 7) + 1);
    if sample.whole {
        assert!(guessed.end.is_ok(), "a guess that can't be read with: {:?}", guessed.end);
    }
    choices.dialect = corrected(choices.dialect, *other);
    for (at, column) in choices.columns.iter_mut().enumerate().skip(1) {
        column.kind = match (usize::from(how >> 4) + at) % 8 {
            0 => Kind::Date(DateForm::DayFirst),
            1 => Kind::Date(DateForm::MonthFirst),
            2 => Kind::Date(DateForm::Iso),
            3 => Kind::Date(DateForm::UnixSeconds),
            4 => Kind::Date(DateForm::UnixMillis),
            5 => Kind::Text,
            _ => Kind::Number,
        };
    }
    if choices.check().is_ok() {
        read_alike(sample, &choices, usize::from(how >> 1 & 7) + 1);
    }
    Some(guessed)
}

/// Reads a file at once and in pieces, which must be the same.
fn read_alike(sample: Sample<'_>, choices: &Choices, piece: usize) -> Table {
    assert_eq!(choices.check(), Ok(()));
    let whole = read([sample.bytes], choices);
    assert_eq!(read(sample.bytes.chunks(piece), choices), whole, "pieces of {piece}");
    if let Ok(shown) = preview(sample, choices)
        && let Ok(report) = &whole.end
    {
        assert!(shown.rows.len() as u64 <= report.rows.get(), "a preview of rows that are none");
        assert!(shown.not_text <= report.not_text, "bytes that are no text in the sample alone");
    }
    whole
}

fn corrected(dialect: Dialect, bits: u8) -> Dialect {
    let encoding = match bits & 3 {
        0 => Encoding::Utf8,
        1 => Encoding::Utf16Le,
        2 => Encoding::Utf16Be,
        _ => Encoding::Windows1252,
    };
    let separator = match bits >> 2 & 3 {
        0 => Separator::Comma,
        1 => Separator::Semicolon,
        2 => Separator::Tab,
        _ => Separator::Spaces,
    };
    let quote = match bits >> 4 & 3 {
        0 | 1 => Quote::Double,
        2 => Quote::Single,
        _ => Quote::Off,
    };
    let (decimal, grouping) = match bits >> 6 {
        0 => (Decimal::Point, Some(',')),
        1 => (Decimal::Comma, Some('.')),
        2 => (Decimal::Comma, Some('\u{202f}')),
        _ => (Decimal::Point, None),
    };
    Dialect { encoding, separator, quote, decimal, grouping, ..dialect }
}
