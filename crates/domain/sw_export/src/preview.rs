//! A look at an export before it is written, and its text for the clipboard.

use crate::first::{bounded, first};
use crate::modules::BUILT_IN;
use crate::{Chosen, ExportError, Layers, Modules, Opened, WriteError};
use eventfull_export_host::Cell;
use eventfull_export_host::api::{ColumnOwned, DataOwned, ExportErrorOwned, LossOwned, Place, ShapeOwned, TrackOwned, VerdictOwned};
use eventfull_export_module::settings::{OriginSettings, TextSettings, ValueSettings};
use eventfull_export_module::text::{NOT_RECORDED, Wording};
use eventfull_module_host::Dropped;
use std::io::{Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use sw_session_api::{
    EXPORT_FACTS_MAX, EXPORT_PREVIEW_COLUMNS_MAX, EXPORT_PREVIEW_ROWS_MAX, EXPORT_TEXT_MAX, ExportColumnOwned, ExportFactOwned,
    ExportPreviewOwned, ExportRefused, ExportRowOwned, ExportUnfitOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// The first rows of `opened` as `format` writes them, what it does not hold exactly, and why it does not write it at
/// all where it refuses the data or a setting.
///
/// Samples, frames and levels are shown as a table of what the file holds.
///
/// # Errors
///
/// [WriteError] when the data does not read, or no format of its kind takes it.
pub fn preview(opened: Opened, format: &Chosen) -> Result<ExportPreviewOwned, WriteError> {
    let (title, sources) = opened.fit(format)?.parts();
    let (verdict, refused) = match format.check(&title, &sources) {
        Ok(verdict) => (verdict, None),
        Err(ExportError::Module(why)) => (VerdictOwned { losses: Vec::new(), files: Vec::new() }, Some(unfit(why)?)),
        Err(error) => return Err(error.into()),
    };
    let [source] = sources;
    let losses: Vec<String> = verdict.losses.iter().map(|loss| told(loss, source.track())).collect();
    let mut shown = look(Opened::of(title, source).table()?, format)?;
    shown.says_losses = first(losses.iter().map(|loss| bounded(loss)));
    shown.says_refused = refused;
    shown.dropped = first(format.dropped().iter().map(|(group, dropped)| not_taken(group, dropped)));
    Ok(shown)
}

/// The refusal `why` for the window; what is no word on the data or a setting stays an error.
fn unfit(why: ExportErrorOwned) -> Result<ExportUnfitOwned, ExportError> {
    match why {
        ExportErrorOwned::Unfit { reason, .. } => Ok(ExportUnfitOwned {
            group: MaxLen::default(),
            field: MaxLen::default(),
            reason: bounded(&reason),
        }),
        ExportErrorOwned::Setting { group, field, reason } => Ok(ExportUnfitOwned {
            group: bounded(&group),
            field: bounded(&field),
            reason: bounded(&reason),
        }),
        other => Err(ExportError::Module(other)),
    }
}

/// A setting of `group` that is not taken.
fn not_taken(group: &str, dropped: &Dropped) -> ExportUnfitOwned {
    ExportUnfitOwned {
        group: bounded(group),
        field: bounded(&dropped.field),
        reason: bounded(&format!("In the settings of the {}: {}", dropped.source, dropped.why)),
    }
}

/// `loss` as a sentence, with the name of the column or channel of `track` it is of.
fn told(loss: &LossOwned, track: &TrackOwned) -> String {
    let Place::Part { part, .. } = loss.place else {
        return loss.text.clone();
    };
    let at = usize::from(part);
    let name = match &track.shape {
        ShapeOwned::Table { columns, .. } => columns.get(at).map(|column| &column.name),
        ShapeOwned::Samples { channels, .. } => channels.get(at).map(|channel| &channel.name),
        ShapeOwned::CanFrames { buses, .. } => buses.get(at),
        ShapeOwned::Levels { signals, .. } => signals.get(at),
        ShapeOwned::Unknown(_) => None,
    };
    name.map_or_else(|| loss.text.clone(), |name| format!("{name}: {}", loss.text))
}

/// The first rows of `opened`, a table, as the settings of `format` word them.
fn look(opened: Opened, format: &Chosen) -> Result<ExportPreviewOwned, WriteError> {
    let (title, [mut source]) = opened.parts();
    let block = source.next().map_err(ExportError::Source)?;
    let track = source.track();
    let ShapeOwned::Table { columns, rows } = &track.shape else {
        return Err(ExportError::Answer("a table that is none".to_owned()).into());
    };
    let wording = Wording::new(track.clock, format.group::<ValueSettings>(), format.group::<TextSettings>().decimal_sign);
    let heads = columns.iter().take(EXPORT_PREVIEW_COLUMNS_MAX).map(|column| ExportColumnOwned {
        name: bounded(&wording.name(column)),
        unit: bounded(wording.unit(column)),
        about: bounded(&column.description),
    });
    // As in the file: the decimals asked for are the columns'.
    let exact = wording.exact();
    let facts = if format.group::<OriginSettings>().facts {
        &*track.facts
    } else {
        &[]
    };
    let facts = facts.iter().take(EXPORT_FACTS_MAX).map(|fact| ExportFactOwned {
        name: bounded(&fact.name),
        value: bounded(&exact.text(Cell::from(&fact.value)).unwrap_or_else(|| NOT_RECORDED.to_owned())),
        unit: bounded(exact.fact_unit(fact)),
    });
    Ok(ExportPreviewOwned {
        title: bounded(&title),
        columns_total: Count::new(u32::try_from(columns.len()).unwrap_or(u32::MAX)),
        rows_total: rows.map(Count::new),
        columns: first(heads),
        rows: first(block.as_ref().map_or_else(Vec::new, |block| shown(block, columns, &wording))),
        facts: first(facts),
        says_losses: MaxLen::default(),
        says_refused: None,
        dropped: MaxLen::default(),
    })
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

/// The format [text] writes, with the settings of `layers`: tab-separated values, which a spreadsheet pastes as cells,
/// without the facts of where they come from.
///
/// # Errors
///
/// [ExportRefused::Settings] for a layer that is no settings.
pub fn text_format(modules: &Modules, layers: &Layers<'_>) -> Result<Chosen, ExportRefused> {
    modules.choose(&format!("{BUILT_IN}/tsv"), layers).map(Chosen::plain)
}

/// Every row of `opened` in `format`, a text of one file.
///
/// # Errors
///
/// [ExportRefused::TextTooLong] past [EXPORT_TEXT_MAX]; else whatever the source fails with.
pub fn text(opened: Opened, format: &Chosen) -> Result<MaxLen<String, EXPORT_TEXT_MAX>, WriteError> {
    let (title, mut sources) = opened.fit(format)?.parts();
    let mut out = Capped(Cursor::new(Vec::new()));
    match format.export_to(&title, &mut sources, &mut out) {
        Ok(()) => {}
        Err(ExportError::Write(error)) if error.kind() == ErrorKind::FileTooLarge => return Err(WriteError::TOO_LONG),
        Err(error) => return Err(error.into()),
    }
    let text = String::from_utf8(out.0.into_inner()).map_err(|e| ExportError::Answer(e.to_string()))?;
    MaxLen::new(text).ok().ok_or(WriteError::TOO_LONG)
}

impl WriteError {
    /// The refusal of a text past the clipboard's limit.
    const TOO_LONG: Self = Self::Open(crate::OpenError::Refused(ExportRefused::TextTooLong { max: Bytes::new(EXPORT_TEXT_MAX as u32) }));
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
