//! A look at an export before it is written, and its text for the clipboard.

use crate::opened::Boxed;
use crate::{Opened, WriteError, Writer, lanes};
use core::ops::ControlFlow;
use eventfull_export_base::{ExportError, Loss, Options, Rows, SamplesTable, Source, Tsv, Wording, export_to};
use std::io::{Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use sw_session_api::{
    EXPORT_FACTS_MAX, EXPORT_LOSSES_MAX, EXPORT_PREVIEW_COLUMNS_MAX, EXPORT_PREVIEW_ROWS_MAX, EXPORT_TEXT_MAX, ExportColumnOwned,
    ExportFactOwned, ExportPreviewOwned, ExportRefused, ExportRowOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// The format [text] writes, whose settings count for it.
pub const TEXT_FORMAT: &str = "tsv";
/// What stands in a preview for a value not recorded.
const NOT_RECORDED: &str = eventfull_export_base::NOT_RECORDED;

/// The start of `text` that fits `MAX` bytes, whole characters only.
pub(crate) fn bounded<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&end| end <= MAX).last();
    let cut = text.get(..end.unwrap_or(0)).unwrap_or_default().to_owned();
    MaxLen::new(cut).expect("cut to MAX")
}

/// The first `MAX` of `list`.
fn first<T, const MAX: usize>(list: impl IntoIterator<Item = T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list.into_iter().take(MAX).collect()).expect("taken up to MAX")
}

/// `opened` as a table, whatever it is: what a preview shows of it and the clipboard takes.
fn table(opened: Opened) -> Result<Box<dyn Source>, WriteError> {
    Ok(match opened {
        Opened::Table(table) => table,
        Opened::Samples(samples) => Box::new(SamplesTable::new(Boxed(samples))?),
        Opened::Frames(frames) => lanes::frames_table(frames).map_err(WriteError::Open)?,
        Opened::Levels(levels) => lanes::levels_table(levels).map_err(WriteError::Open)?,
    })
}

/// The first rows of `opened` as `writer` writes them with `options`, and what it does not hold exactly. A log or
/// levels are shown as a table of what the file holds.
///
/// # Errors
///
/// [WriteError] when the data does not read, or the writer does not take it.
pub fn preview(opened: Opened, writer: Writer, options: Options) -> Result<ExportPreviewOwned, WriteError> {
    let losses = match (&opened, writer) {
        // A table's losses depend on its columns, which `look` has.
        (Opened::Table(_) | Opened::Samples(_), Writer::Table(format)) => {
            let mut table = table(opened)?;
            let losses = format.losses(table.head(), &options);
            return Ok(look(&mut *table, options, losses)?);
        }
        (Opened::Samples(samples), Writer::Samples(format)) => {
            format.fits(samples.head()).map_err(ExportError::from)?;
            // The table has the time in front of the channels.
            let shifted = |loss: Loss| Loss { column: loss.column.map(|channel| channel + 1), ..loss };
            format.losses(samples.head()).into_iter().map(shifted).collect()
        }
        // What a log loses is of the whole file, not of a column shown.
        (Opened::Frames(frames), Writer::Frames(format)) => format.losses(frames.head()),
        (Opened::Levels(levels), Writer::Levels(format)) => format.losses(levels.head()),
        _ => return Err(WriteError::FORMAT),
    };
    Ok(look(&mut *table(opened)?, options, losses)?)
}

/// The first rows of `source` as `options` word them, with `losses` told.
fn look(source: &mut dyn Source, options: Options, losses: Vec<Loss>) -> Result<ExportPreviewOwned, ExportError> {
    let head = source.head().clone();
    let mut rows = Rows::of(&head);
    source.next(&mut rows).map_err(ExportError::Source)?;
    let wording = Wording::new(&head, options);
    let cell = |value: &_| match wording.text(value) {
        Some(text) if text.is_empty() => None,
        Some(text) => Some(bounded(&text)),
        None => Some(bounded(NOT_RECORDED)),
    };
    let shown = rows
        .iter()
        .take(EXPORT_PREVIEW_ROWS_MAX)
        .map(|row| ExportRowOwned { cells: first(row.iter().map(cell)) });
    let columns = head.columns().iter().take(EXPORT_PREVIEW_COLUMNS_MAX).map(|column| ExportColumnOwned {
        name: bounded(&wording.name(column)),
        unit: bounded(wording.unit(column)),
        about: bounded(&column.description),
    });
    let facts = if options.provenance { head.facts() } else { &[] };
    // As in the file: the decimals asked for are the columns'.
    let exact = wording.exact();
    let facts = facts.iter().take(EXPORT_FACTS_MAX).map(|fact| ExportFactOwned {
        name: bounded(&fact.name),
        value: bounded(&exact.text(&fact.value).unwrap_or_else(|| NOT_RECORDED.to_owned())),
        unit: bounded(exact.fact_unit(fact)),
    });
    let losses = losses.into_iter().take(EXPORT_LOSSES_MAX).map(|loss| {
        let column = loss.column.and_then(|at| head.columns().get(at));
        bounded(&column.map_or_else(|| loss.kind.to_string(), |column| format!("{}: {}", column.name, loss.kind)))
    });
    Ok(ExportPreviewOwned {
        title: bounded(head.title()),
        columns_total: Count::new(u32::try_from(head.columns().len()).unwrap_or(u32::MAX)),
        rows_total: head.rows().map(Count::new),
        columns: first(columns),
        rows: first(shown),
        facts: first(facts),
        losses: first(losses),
    })
}

/// Every row of `opened` as tab-separated text under its columns' names, as `options` word it, without the facts of
/// where it comes from.
///
/// # Errors
///
/// [ExportRefused::TextTooLong] past [EXPORT_TEXT_MAX]; else whatever the source fails with.
pub fn text(opened: Opened, options: Options) -> Result<MaxLen<String, EXPORT_TEXT_MAX>, TextError> {
    text_of(&mut *table(opened).map_err(TextError::Export)?, options)
}

/// [text] of a table.
pub(crate) fn text_of(source: &mut dyn Source, options: Options) -> Result<MaxLen<String, EXPORT_TEXT_MAX>, TextError> {
    let options = Options { provenance: false, ..options };
    let mut out = Capped(Cursor::new(Vec::new()));
    let too_long = || TextError::TooLong(ExportRefused::TextTooLong { max: Bytes::new(EXPORT_TEXT_MAX as u32) });
    match export_to(source, &Tsv, options, &mut out, &|_| ControlFlow::Continue(())) {
        Ok(_) => {}
        Err(ExportError::Write(error)) if error.kind() == ErrorKind::FileTooLarge => return Err(too_long()),
        Err(error) => return Err(TextError::Export(error.into())),
    }
    let text = String::from_utf8(out.0.into_inner()).map_err(|e| TextError::Export(ExportError::Encode(Box::new(e)).into()))?;
    MaxLen::new(text).ok().ok_or_else(too_long)
}

/// Why the text of an export was not given.
#[derive(Debug)]
pub enum TextError {
    /// It takes more than [EXPORT_TEXT_MAX] bytes.
    TooLong(ExportRefused),
    /// The export failed.
    Export(WriteError),
}

impl core::fmt::Display for TextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooLong(why) => write!(f, "{why}"),
            Self::Export(e) => write!(f, "{e}"),
        }
    }
}

impl core::error::Error for TextError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::TooLong(_) => None,
            Self::Export(e) => Some(e),
        }
    }
}

/// A buffer that takes at most [EXPORT_TEXT_MAX] bytes.
struct Capped(Cursor<Vec<u8>>);

impl Write for Capped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let end = usize::try_from(self.0.position()).ok().and_then(|at| at.checked_add(bytes.len()));
        if end.is_none_or(|end| end > EXPORT_TEXT_MAX) {
            return Err(Error::from(ErrorKind::FileTooLarge));
        }
        self.0.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl Seek for Capped {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}
