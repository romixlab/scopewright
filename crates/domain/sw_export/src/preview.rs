//! A look at an export before it is written, and its text for the clipboard.

use crate::first::{bounded, first};
use crate::modules::BUILT_IN;
use crate::opened::Sources;
use crate::{Chosen, ExportError, Layers, Modules, OpenError, Opened, Origin, WriteError};
use eventfull_export_host::Cell;
use eventfull_export_host::api::{
    ColumnOwned, DataOwned, ExportErrorOwned, FactOwned, LossOwned, Place, Preview, ShapeOwned, TrackOwned, VerdictOwned,
};
use eventfull_export_module::settings::{OriginSettings, TextSettings, ValueSettings};
use eventfull_export_module::text::{NOT_RECORDED, Wording};
use eventfull_module_host::Dropped;
use std::io::{Cursor, Error, ErrorKind, Seek, SeekFrom, Write};
use std::ops::ControlFlow;
use sw_capture::Captures;
use sw_describe::Describers;
use sw_session_api::{
    EXPORT_FACTS_MAX, EXPORT_PREVIEW_ROWS_MAX, EXPORT_PREVIEW_TEXT_MAX, EXPORT_TEXT_MAX, ExportColumnOwned, ExportFactOwned,
    ExportPreviewOwned, ExportRefused, ExportRowOwned, ExportShown, ExportUnfitOwned, ExportWhatOwned,
};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// Most rows, samples, frames, changes or steps the first lines of a text are written of.
const TEXT_ROWS_MAX: usize = 32;
/// Most lines of a text shown.
const TEXT_LINES_MAX: usize = 40;

/// What an export is asked of.
#[derive(Clone, Copy)]
pub struct Asked<'a> {
    /// The session's recordings.
    pub captures: &'a Captures,
    /// What of them.
    pub what: &'a ExportWhatOwned,
    /// Where they come from.
    pub origin: &'a Origin,
    /// Those that tell the items of the types they know.
    pub describers: &'a Describers,
}

impl Asked<'_> {
    /// The data, to be read once.
    fn open(&self) -> Result<Opened, OpenError> {
        crate::kinds::open(self.captures, self.what, self.origin, self.describers)
    }
}

/// How the file `format` writes of `asked` will look, what it does not hold exactly, and why it does not write it at all
/// where it refuses the data or a setting.
///
/// The format says how: as its first lines, as a table, as sound or as arrays.
///
/// # Errors
///
/// [WriteError] when the data does not read, or the format does not take it.
pub fn preview(asked: Asked<'_>, format: &Chosen) -> Result<ExportPreviewOwned, WriteError> {
    let opened = asked.open()?.fit(format)?;
    let (title, head) = (opened.title().to_owned(), opened.source().track().clone());
    let sources = match opened.parts() {
        Ok((_, sources)) => sources,
        Err(why @ OpenError::Scales) => {
            let refused = ExportUnfitOwned {
                group: MaxLen::default(),
                field: MaxLen::default(),
                reason: bounded(&why.to_string()),
            };
            let shown = about(&title, &head, (format, &nothing()));
            return Ok(ExportPreviewOwned { says_refused: Some(refused), ..shown });
        }
        Err(error) => return Err(error.into()),
    };
    look(asked, format, (&title, sources))
}

/// The look at the file that `format` writes of `sources`, the runs of what is `asked`, under `title`.
fn look(asked: Asked<'_>, format: &Chosen, (title, sources): (&str, Sources)) -> Result<ExportPreviewOwned, WriteError> {
    let (verdict, refused) = verdict_of(format.check(title, &sources))?;
    let losses = losses(&verdict, &sources);
    let rows_total = sources.iter().map(|source| recorded(source.track())).sum::<Option<u64>>();
    let is_apart = sources.len() > 1;
    // Of several runs the first is shown: all have its columns.
    let source = sources.into_iter().next().ok_or(OpenError::NotSeries)?;
    let mut shown = about(title, source.track(), (format, &verdict));
    shown.says_losses = first(losses.iter().map(|loss| bounded(loss)));
    shown.dropped = first(format.dropped().iter().map(|(group, dropped)| not_taken(group, dropped)));
    // A file that is refused has no first lines.
    if refused.is_none() || shown.shown != ExportShown::Text {
        fill(&mut shown, asked, format, Opened::of(title.to_owned(), source))?;
    }
    if is_apart {
        shown.rows_total = rows_total.map(Count::new);
    }
    shown.says_refused = refused;
    Ok(shown)
}

/// What the file does not hold exactly, each sentence once: runs often lose the same.
pub(crate) fn losses(verdict: &VerdictOwned, sources: &Sources) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for loss in &verdict.losses {
        let of = match loss.place {
            Place::Part { track, .. } => sources.get(usize::from(track)),
            _ => None,
        };
        let sentence = of.map_or_else(|| loss.text.clone(), |source| told(loss, source.track()));
        if !all.contains(&sentence) {
            all.push(sentence);
        }
    }
    all
}

/// The rows of `track` that were recorded; `None` where they are not counted before they are read.
fn recorded(track: &TrackOwned) -> Option<u64> {
    let missing = match &track.shape {
        ShapeOwned::Samples { missing, .. } => (*missing)?,
        _ => 0,
    };
    track.shape.length()?.checked_sub(missing)
}

/// Gives `shown` the start of the file, in the way it is shown.
fn fill(shown: &mut ExportPreviewOwned, asked: Asked<'_>, format: &Chosen, opened: Opened) -> Result<(), WriteError> {
    match (shown.shown, asked.what) {
        (ExportShown::Text, _) => {
            let (title, mut sources) = opened.parts()?;
            shown.text = start_of(&title, &mut sources, format)?;
        }
        (ExportShown::Table | ExportShown::Arrays, _) => rows(opened.table()?, format, shown)?,
        (ExportShown::Sound, ExportWhatOwned::Series(sound)) => shown.waves = crate::series::waves(asked.captures, sound)?,
        _ => {}
    }
    Ok(())
}

/// What the format answered of the file, and why it refuses it.
fn verdict_of(checked: Result<VerdictOwned, ExportError>) -> Result<(VerdictOwned, Option<ExportUnfitOwned>), WriteError> {
    match checked {
        Ok(verdict) => Ok((verdict, None)),
        Err(ExportError::Module(why)) => Ok((nothing(), Some(unfit(why)?))),
        Err(error) => Err(error.into()),
    }
}

/// The verdict on a file that is refused.
fn nothing() -> VerdictOwned {
    VerdictOwned { losses: Vec::new(), files: Vec::new(), about: Vec::new() }
}

/// How files of `format` are shown.
fn shown_as(format: &Chosen) -> ExportShown {
    match format.preview() {
        // The first lines are written by the format itself, of values.
        Preview::Text if format.has_network() => ExportShown::HeldBack,
        Preview::Text => ExportShown::Text,
        Preview::Rows => ExportShown::Table,
        Preview::Sound => ExportShown::Sound,
        Preview::Arrays => ExportShown::Arrays,
        Preview::None | Preview::Unknown(_) => ExportShown::Nothing,
    }
}

/// The start of the file `format` writes of `sources`: whole lines, unless the first is too long.
fn start_of(title: &str, sources: &mut Sources, format: &Chosen) -> Result<MaxLen<String, EXPORT_PREVIEW_TEXT_MAX>, WriteError> {
    let bytes = format.start_of(title, sources, TEXT_ROWS_MAX)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut start = String::new();
    for line in text.split_inclusive('\n').take(TEXT_LINES_MAX) {
        // the app's own characters for a control one, which a program's file may hold
        let line = line.trim_end_matches(['\n', '\r']).replace(|c: char| c.is_control() && c != '\t', "\u{fffd}") + "\n";
        if start.len() + line.len() > EXPORT_PREVIEW_TEXT_MAX && !start.is_empty() {
            break;
        }
        start.push_str(&line);
    }
    Ok(bounded(&start))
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
        ShapeOwned::Samples { channels, .. } | ShapeOwned::SampleBlocks { channels, .. } => channels.get(at).map(|channel| &channel.name),
        ShapeOwned::CanFrames { buses, .. } => buses.get(at),
        ShapeOwned::Levels { signals, .. } => signals.get(at),
        ShapeOwned::Grid { cell, .. } => Some(&cell.name),
        ShapeOwned::Unknown(_) => None,
    };
    name.map_or_else(|| loss.text.clone(), |name| format!("{name}: {}", loss.text))
}

/// The wording of `format` for the values of `track`.
fn wording(track: &TrackOwned, format: &Chosen) -> Wording {
    Wording::new(track.clock, format.group::<ValueSettings>(), format.group::<TextSettings>().decimal_sign)
}

/// `facts` as `wording` has them, exact.
fn worded(facts: &[FactOwned], wording: &Wording) -> MaxLen<Vec<ExportFactOwned>, EXPORT_FACTS_MAX> {
    let exact = wording.exact();
    first(facts.iter().map(|fact| ExportFactOwned {
        name: bounded(&fact.name),
        value: bounded(&exact.text(Cell::from(&fact.value)).unwrap_or_else(|| NOT_RECORDED.to_owned())),
        unit: bounded(exact.fact_unit(fact)),
    }))
}

/// What is known of the file of `track`, called `title`, before a value of it is read.
fn about(title: &str, track: &TrackOwned, (format, verdict): (&Chosen, &VerdictOwned)) -> ExportPreviewOwned {
    let wording = wording(track, format);
    let facts = if format.group::<OriginSettings>().facts {
        &*track.facts
    } else {
        &[]
    };
    ExportPreviewOwned {
        title: bounded(title),
        shown: shown_as(format),
        says_file: worded(&verdict.about, &wording),
        text: MaxLen::default(),
        waves: MaxLen::default(),
        columns_total: Count::new(0),
        rows_total: track.shape.length().map(Count::new),
        columns: MaxLen::default(),
        rows: MaxLen::default(),
        facts: worded(facts, &wording),
        says_losses: MaxLen::default(),
        says_refused: None,
        dropped: MaxLen::default(),
    }
}

/// Puts the first rows of `opened`, a table, in `shown` as the settings of `format` word them.
fn rows(mut opened: Opened, format: &Chosen, shown: &mut ExportPreviewOwned) -> Result<(), WriteError> {
    let source = opened.source_mut();
    let block = source.next().map_err(ExportError::Source)?;
    let track = source.track();
    let ShapeOwned::Table { columns, rows } = &track.shape else {
        return Err(ExportError::Answer("a table that is none".to_owned()).into());
    };
    let wording = wording(track, format);
    shown.columns_total = Count::new(u32::try_from(columns.len()).unwrap_or(u32::MAX));
    shown.rows_total = rows.map(Count::new);
    shown.columns = first(columns.iter().map(|column| ExportColumnOwned {
        name: bounded(&wording.name(column)),
        unit: bounded(wording.unit(column)),
        about: bounded(&column.description),
    }));
    shown.rows = first(block.as_ref().map_or_else(Vec::new, |block| first_of(block, columns, &wording)));
    Ok(())
}

/// The first rows of `block`, of `columns`, as `wording` has them.
fn first_of(block: &DataOwned, columns: &[ColumnOwned], wording: &Wording) -> Vec<ExportRowOwned> {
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
    let (title, mut sources) = opened.fit(format)?.parts()?;
    let mut out = Capped(Cursor::new(Vec::new()));
    match format.export_to(&title, &mut sources, &mut out, &|_| ControlFlow::Continue(())) {
        Ok(()) => {}
        Err(ExportError::Write(error)) if error.kind() == ErrorKind::FileTooLarge => return Err(WriteError::TOO_LONG),
        Err(error) => return Err(error.into()),
    }
    let text = String::from_utf8(out.0.into_inner()).map_err(|e| ExportError::Answer(e.to_string()))?;
    MaxLen::new(text).ok().ok_or(WriteError::TOO_LONG)
}

impl WriteError {
    /// The refusal of a text past the clipboard's limit.
    const TOO_LONG: Self = Self::Open(OpenError::Refused(ExportRefused::TextTooLong { max: Bytes::new(EXPORT_TEXT_MAX as u32) }));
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
