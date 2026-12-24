//! A look at an export before it is written, and its text for the clipboard.

use crate::{Format, Options, format};
use eventfull_export_host::api::{ColumnOwned, DataOwned, LossOwned, Place, ShapeOwned};
use eventfull_export_host::{Cell, ExportError, Source};
use eventfull_export_module::settings::OriginSettings;
use eventfull_export_module::text::{NOT_RECORDED, Wording};
use std::io::{Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use sw_session_api::{
    EXPORT_FACTS_MAX, EXPORT_LOSSES_MAX, EXPORT_PREVIEW_COLUMNS_MAX, EXPORT_PREVIEW_ROWS_MAX, EXPORT_TEXT_MAX, ExportColumnOwned,
    ExportFactOwned, ExportPreviewOwned, ExportRefused, ExportRowOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// The format [text] writes, whose settings count for it.
pub const TEXT_FORMAT: &str = "tsv";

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
pub fn preview(source: &mut dyn Source, format: &Format, options: &Options) -> Result<ExportPreviewOwned, ExportError> {
    let losses = format.check(source, options)?.losses;
    let block = source.next().map_err(ExportError::Source)?;
    let track = source.track();
    let ShapeOwned::Table { columns, rows } = &track.shape else {
        return Err(ExportError::Answer("a preview of what is no table".to_owned()));
    };
    let wording = Wording::new(track.clock, options.values, options.text.decimal_sign);
    let heads = columns.iter().take(EXPORT_PREVIEW_COLUMNS_MAX).map(|column| ExportColumnOwned {
        name: bounded(&wording.name(column)),
        unit: bounded(wording.unit(column)),
        about: bounded(&column.description),
    });
    let facts = if options.origin.facts { &*track.facts } else { &[] };
    // As in the file: the decimals asked for are the columns'.
    let exact = wording.exact();
    let facts = facts.iter().take(EXPORT_FACTS_MAX).map(|fact| ExportFactOwned {
        name: bounded(&fact.name),
        value: bounded(&exact.text(Cell::from(&fact.value)).unwrap_or_else(|| NOT_RECORDED.to_owned())),
        unit: bounded(exact.fact_unit(fact)),
    });
    let losses = losses.iter().take(EXPORT_LOSSES_MAX).map(|loss| bounded(&told(loss, columns)));
    Ok(ExportPreviewOwned {
        title: bounded(&track.name),
        columns_total: Count::new(u32::try_from(columns.len()).unwrap_or(u32::MAX)),
        rows_total: rows.map(Count::new),
        columns: first(heads),
        rows: first(block.as_ref().map_or_else(Vec::new, |block| shown(block, columns, &wording))),
        facts: first(facts),
        losses: first(losses),
    })
}

/// `loss` as a sentence, with the name of the one of `columns` it is of.
fn told(loss: &LossOwned, columns: &[ColumnOwned]) -> String {
    let column = match loss.place {
        Place::Part { part, .. } => columns.get(usize::from(part)),
        _ => None,
    };
    column.map_or_else(|| loss.text.clone(), |column| format!("{}: {}", column.name, loss.text))
}

/// The first rows of `block`, of `columns`, as `wording` has them.
fn shown(block: &DataOwned, columns: &[ColumnOwned], wording: &Wording) -> Vec<ExportRowOwned> {
    let DataOwned::Table(cells) = block else { return Vec::new() };
    let text = |cell: Cell<'_>| match wording.text(cell) {
        Some(text) if text.is_empty() => None,
        Some(text) => Some(bounded(&text)),
        None => Some(bounded(NOT_RECORDED)),
    };
    let row = |row: usize| ExportRowOwned {
        cells: first(columns.iter().zip(cells).map(|(column, cells)| text(Cell::of(column.kind, cells, row)))),
    };
    let rows = cells.first().map_or(0, |cells| cells.values.len());
    (0..rows.min(EXPORT_PREVIEW_ROWS_MAX)).map(row).collect()
}

/// Every row of `source` as tab-separated text under its columns' names, as `options` word it, without the facts of
/// where it comes from.
///
/// # Errors
///
/// [ExportRefused::TextTooLong] past [EXPORT_TEXT_MAX]; else whatever the source fails with.
pub fn text(source: &mut dyn Source, options: &Options) -> Result<MaxLen<String, EXPORT_TEXT_MAX>, TextError> {
    let options = Options { origin: OriginSettings { facts: false }, ..*options };
    let format = format(TEXT_FORMAT).ok_or_else(|| TextError::Export(ExportError::Answer("its text format is gone".to_owned())))?;
    let mut out = Capped(Cursor::new(Vec::new()));
    let too_long = || TextError::TooLong(ExportRefused::TextTooLong { max: Bytes::new(EXPORT_TEXT_MAX as u32) });
    match format.export_to(source, &options, &mut out) {
        Ok(_) => {}
        Err(ExportError::Write(error)) if error.kind() == ErrorKind::FileTooLarge => return Err(too_long()),
        Err(error) => return Err(TextError::Export(error)),
    }
    let text = String::from_utf8(out.0.into_inner()).map_err(|e| TextError::Export(ExportError::Answer(e.to_string())))?;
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
