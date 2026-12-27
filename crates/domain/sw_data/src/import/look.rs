//! How a text reads as a table: a guess with its reasons, or the choices of a person tried out.

use super::convert::{choices_in, choices_out, columns_out, dialect_in, layout_in, line_out};
use super::message::cut;
use crate::names::is_unseen;
use std::collections::{HashMap, HashSet};
use sw_data_api::{
    CsvChoicesOwned, GUESS_WHY_MAX, GuessOf, GuessSure, GuessWhyOwned, ImportPreviewOwned, PREVIEW_COLUMNS_MAX, PreviewCellOwned,
    PreviewRowOwned, TimesColumnOwned, WallTime,
};
use sw_import_csv::{
    Block, Cells, Choices, ColumnChoice, ColumnWhy, CsvError, Guessed, Kind, NAME_BYTES_MAX, PreviewRow, Reader, Reason, Role, Sample,
    Sureness, Why, guess, guess_columns,
};
use ww_api::prelude::*;
use ww_si::{Count, Index};

/// How much of the text is read at a time for the date in its first row.
const FIRST_ROW_PIECE_MAX: usize = 4_096;
/// The most line ends of a sample that is looked at. A guess holds every row several times over, and a row of one digit
/// takes a hundred times its bytes: 1 MiB of them would not fit into the memory of the process.
const LINE_ENDS_MAX: usize = 1 << 16;

/// Reads `sample` as `given` says, or as it looks.
///
/// Choices without columns have these guessed under the rest of them, with the reasons of the columns alone. Names and
/// units that are guessed hold no character that is not seen, and stay unlike each other.
///
/// # Errors
///
/// Those of the reader: a text without values or that is none, and choices that contradict each other.
pub(crate) fn look(sample: Sample<'_>, given: Option<CsvChoicesOwned>) -> Result<ImportPreviewOwned, CsvError> {
    let sample = first_lines(sample);
    match given {
        None => {
            let mut guessed = guess(sample)?;
            clean(&mut guessed.choices.columns);
            let guesses = whys_of_text(&guessed.why).into_iter().chain(whys_of_columns(&guessed.why.columns)).collect();
            let choices = choices_out(&guessed.choices);
            shown(sample, &guessed.choices, choices, guesses, times_guessed(&guessed))
        }
        Some(given) if given.columns.is_empty() => {
            let mut guessed = guess_columns(sample, dialect_in(&given)?, layout_in(&given)?)?;
            guessed.choices.utc_offset = Some(given.utc_offset);
            clean(&mut guessed.choices.columns);
            let guesses = whys_of_columns(&guessed.why.columns).collect();
            let choices = CsvChoicesOwned { columns: columns_out(&guessed.choices.columns), ..given };
            shown(sample, &guessed.choices, choices, guesses, times_guessed(&guessed))
        }
        Some(given) => {
            let choices = choices_in(&given)?;
            shown(sample, &choices, given, Vec::new(), times_given(sample, &choices))
        }
    }
}

/// `sample` up to its line end number [LINE_ENDS_MAX].
fn first_lines(sample: Sample<'_>) -> Sample<'_> {
    // each line has one of these bytes at its end, in every encoding
    let mut ends = (1_usize..).zip(sample.bytes).filter(|(_, byte)| matches!(**byte, b'\n' | b'\r'));
    let Some((behind, _)) = ends.nth(LINE_ENDS_MAX - 1) else {
        return sample;
    };
    // a character of UTF-16 stays whole
    match sample.bytes.get(..behind.next_multiple_of(2)) {
        Some(bytes) if bytes.len() < sample.bytes.len() => Sample { bytes, whole: false },
        _ => sample,
    }
}

/// A column of times: its place, and why it seems to be one.
type Times = Option<(usize, String)>;

/// The answer: `choices` are `contract` in the words of the reader.
fn shown(
    sample: Sample<'_>,
    choices: &Choices,
    contract: CsvChoicesOwned,
    guesses: Vec<GuessWhyOwned>,
    times: Times,
) -> Result<ImportPreviewOwned, CsvError> {
    let preview = sw_import_csv::preview(sample, choices)?;
    let times = times.and_then(|(at, why)| {
        let column = Index::new(u32::try_from(at).ok()?);
        Some(TimesColumnOwned { column, why: cut(&why), first: first_date(sample, choices, at) })
    });
    let left_out = choices.columns.len().saturating_sub(PREVIEW_COLUMNS_MAX);
    Ok(ImportPreviewOwned {
        choices: contract,
        rows: MaxLen::new_unchecked(preview.rows.into_iter().map(row_out).collect()),
        left_out: Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
        guesses: MaxLen::new_unchecked(guesses),
        times,
    })
}

fn row_out(row: PreviewRow) -> PreviewRowOwned {
    let cells = row.cells.into_iter().take(PREVIEW_COLUMNS_MAX);
    let cells = cells.map(|cell| PreviewCellOwned { text: cut(&cell.text), is_refused: cell.refused });
    PreviewRowOwned {
        line: line_out(row.line),
        cells: MaxLen::new_unchecked(cells.collect()),
    }
}

fn why_out(of: GuessOf, reason: &Reason) -> GuessWhyOwned {
    GuessWhyOwned {
        of,
        why: cut::<GUESS_WHY_MAX>(&reason.text),
        sure: match reason.sure {
            Sureness::Sure => GuessSure::Sure,
            Sureness::Likely => GuessSure::Likely,
            Sureness::Open => GuessSure::Open,
        },
        other: reason.other.as_deref().map(cut),
    }
}

fn whys_of_text(why: &Why) -> [GuessWhyOwned; 6] {
    [
        why_out(GuessOf::Encoding, &why.encoding),
        why_out(GuessOf::Separator, &why.separator),
        why_out(GuessOf::Quote, &why.quote),
        why_out(GuessOf::Decimal, &why.decimal),
        why_out(GuessOf::Head, &why.head),
        why_out(GuessOf::Units, &why.units),
    ]
}

/// The reasons of the columns whose cells are shown.
fn whys_of_columns(columns: &[ColumnWhy]) -> impl Iterator<Item = GuessWhyOwned> {
    (0..).zip(columns).take(PREVIEW_COLUMNS_MAX).flat_map(|(at, why)| {
        let at = Index::new(at);
        [why_out(GuessOf::Kind(at), &why.kind), why_out(GuessOf::Role(at), &why.role)]
    })
}

/// Takes what is not seen out of names and units: no table has it. A name that is another's then gets a number.
fn clean(columns: &mut [ColumnChoice]) {
    let is_clean = |text: &str| !text.contains(is_unseen);
    let mut taken: HashSet<String> = columns.iter().map(|c| c.name.clone()).filter(|name| is_clean(name)).collect();
    let mut numbers = HashMap::<String, u32>::new();
    let mut renamed = HashMap::new();
    for column in columns.iter_mut() {
        if !is_clean(&column.unit) {
            column.unit = without_unseen(&column.unit);
        }
        if !is_clean(&column.name) {
            let name = unlike(&without_unseen(&column.name), &taken, &mut numbers);
            taken.insert(name.clone());
            renamed.insert(std::mem::replace(&mut column.name, name.clone()), name);
        }
    }
    for column in columns {
        if let Role::ErrorOf(of) = &mut column.role
            && let Some(name) = renamed.get(&*of)
        {
            of.clone_from(name);
        }
    }
}

/// `text` without the characters that show nothing or turn the text around them.
pub(crate) fn without_unseen(text: &str) -> String {
    text.replace(char::is_control, " ").replace(is_unseen, "").trim().to_owned()
}

/// `name`, or with the next number behind it where it is taken; `numbers` holds the last one of each name.
pub(crate) fn unlike(name: &str, taken: &HashSet<String>, numbers: &mut HashMap<String, u32>) -> String {
    /// Room for a space and the digits of a number.
    const NUMBER_BYTES_MAX: usize = 11;
    let name = if name.is_empty() { "column" } else { name };
    if !taken.contains(name) {
        return name.to_owned();
    }
    let base = cut::<{ NAME_BYTES_MAX - NUMBER_BYTES_MAX }>(name).into_inner();
    let last = numbers.entry(base.clone()).or_insert(1);
    // ends: a table has far fewer columns than there are numbers
    loop {
        *last += 1;
        let numbered = format!("{base} {last}");
        if !taken.contains(&numbered) {
            return numbered;
        }
    }
}

fn times_guessed(guessed: &Guessed) -> Times {
    let times = guessed.times.as_ref()?;
    Some((usize::try_from(times.column.get()).ok()?, times.why.text.clone()))
}

/// The column of times under choices of a person: the first of dates, else the one a guess finds, if it is read so.
fn times_given(sample: Sample<'_>, choices: &Choices) -> Times {
    let is_date = |column: &ColumnChoice| matches!(column.kind, Kind::Date(_));
    if let Some(at) = choices.columns.iter().position(is_date) {
        return Some((at, "the column holds dates".to_owned()));
    }
    let guessed = guess(sample).ok()?;
    let (at, why) = times_guessed(&guessed)?;
    let (is, seems) = (choices.columns.get(at)?, guessed.choices.columns.get(at)?);
    (is.kind == seems.kind && is.name == seems.name && is.unit == seems.unit).then_some((at, why))
}

/// The date of the column at `at` in the first row.
fn first_date(sample: Sample<'_>, choices: &Choices, at: usize) -> Option<WallTime> {
    let mut choices = choices.clone();
    for (place, column) in choices.columns.iter_mut().enumerate() {
        column.kept = place == at;
    }
    let column = choices.columns.get_mut(at).filter(|column| matches!(column.kind, Kind::Date(_)))?;
    // by itself it is the error of none, and it may have been left out for its name
    column.role = Role::Measured;
    "time".clone_into(&mut column.name);
    let mut reader = Reader::new(choices).ok()?;
    let mut first = None;
    for piece in sample.bytes.chunks(FIRST_ROW_PIECE_MAX) {
        let read = reader.read(piece, |block| {
            first.get_or_insert_with(|| date_of(&block));
        });
        if first.is_some() || read.is_err() {
            return first.flatten();
        }
    }
    let (last, _report) = reader.finish().ok().filter(|_| sample.whole)?;
    date_of(&last?)
}

/// The date in the first cell of `block`.
fn date_of(block: &Block) -> Option<WallTime> {
    match block.columns.first()? {
        Cells::Dates(dates) => dates.first().copied().flatten(),
        Cells::Numbers(_) | Cells::Texts(_) => None,
    }
}
