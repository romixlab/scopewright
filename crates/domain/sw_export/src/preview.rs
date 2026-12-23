//! A look at an export before it is written, and its text for the clipboard.

use core::ops::ControlFlow;
use eventfull_export_core::{ExportError, Format, Options, Rows, Source, Tsv, Wording, export_to};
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
const NOT_RECORDED: &str = eventfull_export_core::NOT_RECORDED;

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

/// The first rows of `source` as `format` writes them with `options`, and what it does not hold exactly.
///
/// # Errors
///
/// [ExportError] when the source does not read.
pub fn preview(source: &mut dyn Source, format: &dyn Format, options: Options) -> Result<ExportPreviewOwned, ExportError> {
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
    let losses = format.losses(&head, &options).into_iter().take(EXPORT_LOSSES_MAX).map(|loss| {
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

/// Every row of `source` as tab-separated text under its columns' names, as `options` word it, without the facts of
/// where it comes from.
///
/// # Errors
///
/// [ExportRefused::TextTooLong] past [EXPORT_TEXT_MAX]; else whatever the source fails with.
pub fn text(source: &mut dyn Source, options: Options) -> Result<MaxLen<String, EXPORT_TEXT_MAX>, TextError> {
    let options = Options { provenance: false, ..options };
    let mut out = Capped(Cursor::new(Vec::new()));
    let too_long = || TextError::TooLong(ExportRefused::TextTooLong { max: Bytes::new(EXPORT_TEXT_MAX as u32) });
    match export_to(source, &Tsv, options, &mut out, &|_| ControlFlow::Continue(())) {
        Ok(_) => {}
        Err(ExportError::Write(error)) if error.kind() == ErrorKind::FileTooLarge => return Err(too_long()),
        Err(error) => return Err(TextError::Export(error)),
    }
    let text = String::from_utf8(out.0.into_inner()).map_err(|e| TextError::Export(ExportError::Encode(Box::new(e))))?;
    MaxLen::new(text).ok().ok_or_else(too_long)
}

/// Why the text of an export was not given.
#[derive(Debug)]
pub enum TextError {
    /// It takes more than [EXPORT_TEXT_MAX] bytes.
    TooLong(ExportRefused),
    /// The export failed.
    Export(ExportError),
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
