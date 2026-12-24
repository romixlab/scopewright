//! The items of a span of a track as a table: a row each, a column per field of their type (FILE-17).
//!
//! The columns come from the definition of the items' type, before any item is read. An item that does not decode keeps
//! its row, with its bytes. A stretch nobody recorded is no row; the facts of the track count them.

use crate::{OpenError, Opened, Origin, about};
use core::error::Error;
use eventfull_export_host::api::{ColumnOwned, DataOwned, FactOwned, Kind, LossKind, LossOwned, Place, Role, ScalarOwned, ShapeOwned, TrackOwned};
use eventfull_export_host::{Cell, ROW_BYTES_MAX, RowError, Rows, Source, SourceError};
use eventfull_store::describe::{Described, track_def_id};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_capture::{Captures, END_ESTIMATED, LaneEntry, LaneItem, LaneReader, TickSpan};
use sw_describe::Describers;
use sw_reader::{ColumnKind, END_FIELD, FieldCell, FieldColumn, ItemColumns, ItemDecoder, ItemValue, PlacedItem};
use sw_session_api::{ExportRefused, ItemsExport};
use ww_tape::{Ends, EventsDef, TrackDefOwned, TrackKindOwned};

/// Half of the clock's range: no recording ends there, an item past it has not ended.
const NO_END: i64 = i64::MAX / 2;
/// Most bytes of the line of an item that does not decode: all of them are in its own column.
const RAW_LINE_BYTES_MAX: usize = 256;
/// Most bytes kept of an item whose row is too large; the rest of the row fits beside them.
const RAW_BYTES_MAX: usize = ROW_BYTES_MAX / 2;
/// Nanoseconds are this power of ten of a second.
const NANO: i8 = -9;
/// Why a track has no items.
const NO_ITEMS: &str = "A series holds samples, not items. Export its samples.";
/// What a file says of items no definition tells.
const UNKNOWN_TYPE: &str = "The type of the items is not known; the column Raw holds their bytes.";

/// Why the items of `track` cannot be exported; `None`: they can.
pub(crate) fn off(captures: &Captures, track: TrackId) -> Option<&'static str> {
    (!about::is(captures, track, has_items)).then_some(NO_ITEMS)
}

/// Whether `asked` can be read, as far as that is known without reading the items.
pub(crate) fn check(captures: &Captures, asked: &ItemsExport) -> Result<(), OpenError> {
    about::defs(captures, &[asked.track], has_items).map(|_| ())
}

/// Whether a track is one of items.
fn has_items(def: &TrackDefOwned) -> bool {
    !matches!(def.kind, TrackKindOwned::Series(_))
}

/// The table of the items `asked` names in `captures`, which come from `origin`, told by `describers` where those know
/// their type.
pub(crate) fn open(captures: &Captures, asked: &ItemsExport, origin: &Origin, describers: &Describers) -> Result<Opened, OpenError> {
    check(captures, asked)?;
    let track = asked.track.track;
    let (def, run) = defined(captures, track)?;
    let span = about::span(asked.span)?;
    let lane = || captures.lane(track, span).map_err(OpenError::Lane);
    let labels = [def.label.clone()];
    let mut facts = about::facts(&labels, span, origin);
    let known = Known::of(lane()?)?;
    facts.extend(known.facts());
    let (decoder, unread) = match ItemDecoder::stored(&def, &run.bundles, describers) {
        Ok(decoder) => (decoder, None),
        Err(error) => (ItemDecoder::untyped(), Some(format!("{UNKNOWN_TYPE} {}", causes(&error)))),
    };
    let fields = decoder.fields();
    let unknown = unread.or_else(|| fields.columns().is_empty().then(|| UNKNOWN_TYPE.to_owned()));
    facts.extend(unknown.map(|why| about::text("Fields", &why)));
    let has = Has::of(&def);
    let columns = columns(has, fields.columns());
    let items = Items {
        track: TrackOwned {
            name: def.label.clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock: about::clock(captures),
            facts,
            // a track still recorded can have more by the time it is read
            shape: ShapeOwned::Table { columns: columns.clone(), rows: None },
        },
        rows: Rows::new(&columns),
        lane: lane()?,
        decoder,
        fields,
        has,
        large: known.large,
    };
    Ok(Opened::of(format!("{} items", def.label), Box::new(items)))
}

/// The definition of `track` by the newest run on its lane, and that run, whose bundles define the types.
fn defined(captures: &Captures, track: TrackId) -> Result<(TrackDefOwned, Arc<Described>), OpenError> {
    let store = captures.store();
    let lane = store.timeline().and_then(|timeline| timeline.track(track)).map_err(OpenError::Store)?;
    let runs = lane.layers.iter().rev().filter_map(|layer| store.described(layer.run).ok());
    let mut defs = runs.filter_map(|run| {
        let def = run.tracks.values().find(|def| track_def_id(def) == track).cloned()?;
        Some((def, run))
    });
    defs.next().ok_or(OpenError::Refused(ExportRefused::WrongTrack))
}

/// `error` and what caused it, in one line.
fn causes(error: &dyn Error) -> String {
    let mut text = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        text.push_str(": ");
        text.push_str(&error.to_string());
        cause = error.source();
    }
    text
}

/// What is known of a lane before its items are given.
#[derive(Default)]
struct Known {
    /// Stretches that were not recorded; those that touch are one.
    stretches: i128,
    /// How long they are together, in nanoseconds.
    missing: i128,
    /// Items of more than [RAW_BYTES_MAX].
    large: u64,
}

impl Known {
    /// Reads `lane` to its end. What is past the last item of a track still recorded is no stretch.
    fn of(mut lane: LaneReader) -> Result<Self, OpenError> {
        let (from, to) = (lane.span().start().0, lane.span().end().0);
        let mut known = Self::default();
        let mut covered: Option<i64> = None;
        while let Some(entry) = lane.next_entry().map_err(OpenError::Store)? {
            let span = match entry {
                LaneEntry::Missing(span) => span,
                LaneEntry::Item(item) => {
                    known.large += u64::from(item.payload.len() > RAW_BYTES_MAX);
                    continue;
                }
            };
            let (start, end) = (span.start().0.max(from), span.end().0.min(to));
            if end > NO_END || end <= start {
                continue;
            }
            if covered.is_none_or(|covered| start > covered) {
                known.stretches += 1;
            }
            let new = covered.map_or(start, |covered| covered.max(start));
            known.missing += i128::from(end.saturating_sub(new).max(0));
            covered = Some(covered.map_or(end, |covered| covered.max(end)));
        }
        Ok(known)
    }

    /// The stretches not recorded, as facts of the track.
    fn facts(&self) -> [FactOwned; 2] {
        let time = ScalarOwned::Decimal { mantissa: self.missing, exponent: NANO };
        [
            about::fact("Stretches not recorded", ScalarOwned::Int(self.stretches)),
            FactOwned { unit: "s".to_owned(), ..about::fact("Time not recorded", time) },
        ]
    }
}

/// What the items of a track have besides their start and their payload.
#[derive(Clone, Copy)]
struct Has {
    /// An end of their own.
    ends: bool,
    /// Flags.
    flags: bool,
}

impl Has {
    fn of(def: &TrackDefOwned) -> Self {
        match &def.kind {
            TrackKindOwned::Events(EventsDef { ends, flags }) => Self { ends: !matches!(ends, Ends::Instants), flags: *flags },
            _ => Self { ends: true, flags: false },
        }
    }

    /// The row of an item over `span`, in the order of [columns].
    fn row<'a>(self, span: TickSpan, line: &'a str, flags: &'a str, fields: Vec<Cell<'a>>, raw: Cell<'a>) -> Vec<Cell<'a>> {
        let mut row = vec![Cell::Time(span.start().0)];
        if self.ends {
            row.push(end(span));
        }
        row.push(Cell::Text(line));
        if self.flags {
            row.push(if flags.is_empty() { Cell::Empty } else { Cell::Text(flags) });
        }
        row.extend(fields);
        row.push(raw);
        row
    }
}

/// The columns of a table of items that have `has` and the fields `fields`.
fn columns(has: Has, fields: &[FieldColumn]) -> Vec<ColumnOwned> {
    let own = |name: &str, description: &str, role, kind| ColumnOwned {
        name: name.to_owned(),
        unit: String::new(),
        description: description.to_owned(),
        role,
        kind,
    };
    let text = Kind::Text { chars_max: None };
    let mut columns = vec![own("Start", "When the item starts.", Role::Start, Kind::Time)];
    if has.ends {
        columns.push(own("End", "When the item ends; not recorded for one still open.", Role::End, Kind::Time));
    }
    columns.push(own("Text", "The item in one line.", Role::Value, text));
    if has.flags {
        columns.push(own("Flags", "The names of the flags set on the item.", Role::Value, text));
    }
    columns.extend(fields.iter().map(|field| ColumnOwned {
        name: field.name.clone(),
        unit: field.unit.clone(),
        description: field.about.clone(),
        role: Role::Value,
        kind: kind(field.kind),
    }));
    let raw = Kind::Bytes { bytes_max: None };
    columns.push(own("Raw", "The bytes of an item whose fields are not in the columns.", Role::Value, raw));
    columns
}

/// The kind of a column of fields, as a format is told it.
fn kind(kind: ColumnKind) -> Kind {
    match kind {
        ColumnKind::Bool => Kind::Bool,
        ColumnKind::Int { min, max } => Kind::Int { min, max },
        ColumnKind::F32 => Kind::F32,
        ColumnKind::F64 => Kind::F64,
        ColumnKind::Text => Kind::Text { chars_max: None },
        ColumnKind::Bytes => Kind::Bytes { bytes_max: None },
    }
}

/// The items of a lane, read in pieces.
struct Items {
    track: TrackOwned,
    lane: LaneReader,
    decoder: ItemDecoder,
    fields: ItemColumns,
    has: Has,
    /// Items of more than [RAW_BYTES_MAX].
    large: u64,
    /// The block being filled.
    rows: Rows,
}

impl Source for Items {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        while !self.rows.is_full() {
            match self.lane.next_entry()? {
                Some(LaneEntry::Item(item)) => self.add(item)?,
                Some(LaneEntry::Missing(_)) => {}
                None => break,
            }
        }
        Ok(self.rows.take())
    }

    fn losses(&self) -> Vec<LossOwned> {
        let text = format!("Items of more than {RAW_BYTES_MAX} bytes are cut where their row is too large: {} here.", self.large);
        let loss = LossOwned { place: Place::Track(0), kind: LossKind::Cut, text };
        if self.large == 0 { Vec::new() } else { vec![loss] }
    }
}

impl Items {
    /// Adds the row of `item`. One too large for a row has its bytes in place of its fields, and says so.
    fn add(&mut self, item: LaneItem) -> Result<(), SourceError> {
        let LaneItem { span, flags, payload } = item;
        let item = PlacedItem {
            start: span.start(),
            end: span.end(),
            nth: 0,
            lasting: None,
            flags,
            payload,
            scale: None,
        };
        let value = self.decoder.decode(&item);
        let (line, flags) = (line(&value), flag_names(flags));
        let fields = self.fields.cells(&value);
        let raw = if value.is_decoded() {
            Cell::Empty
        } else {
            Cell::Bytes(&item.payload)
        };
        let row = self.has.row(span, &line, &flags, fields.iter().map(cell).collect(), raw);
        match self.rows.push(&row) {
            Err(RowError::TooLarge { .. }) => {}
            pushed => return Ok(pushed?),
        }
        let kept = item.payload.get(..RAW_BYTES_MAX).unwrap_or(&item.payload);
        let line = too_large(kept.len(), item.payload.len());
        let none = vec![Cell::Empty; fields.len()];
        Ok(self.rows.push(&self.has.row(span, &line, &flags, none, Cell::Bytes(kept)))?)
    }
}

/// The line of an item too large for a row, of whose `all` bytes `kept` are in the column of its bytes.
fn too_large(kept: usize, all: usize) -> String {
    if kept == all {
        "Too large for a row: its bytes are in the column Raw.".to_owned()
    } else {
        format!("Too large for a row: the column Raw holds the first {kept} of its {all} bytes.")
    }
}

/// Where an item of `span` ends; not recorded for one still open.
fn end(span: TickSpan) -> Cell<'static> {
    if span.end().0 > NO_END {
        Cell::NotRecorded
    } else {
        Cell::Time(span.end().0)
    }
}

/// The line of `item`; of one that does not decode the start of its bytes.
fn line(item: &ItemValue<'_>) -> String {
    let mut line = item.line();
    if !item.is_decoded() && line.len() > RAW_LINE_BYTES_MAX {
        line.truncate(line.floor_char_boundary(RAW_LINE_BYTES_MAX));
        line.push('…');
    }
    line
}

/// The names of the set `flags`; one without a name is told by its bit.
fn flag_names(flags: u32) -> String {
    let set = (0..u32::BITS).map(|bit| (bit, 1_u32 << bit)).filter(|(_, mask)| flags & mask != 0);
    let name = |(bit, mask)| {
        if mask == END_ESTIMATED {
            END_FIELD.to_owned()
        } else {
            format!("bit {bit}")
        }
    };
    set.map(name).collect::<Vec<_>>().join(", ")
}

/// `field` as a cell of a row.
fn cell(field: &FieldCell) -> Cell<'_> {
    match field {
        FieldCell::Empty => Cell::Empty,
        FieldCell::Bool(flag) => Cell::Bool(*flag),
        FieldCell::Int(value) => Cell::Int(*value),
        FieldCell::F32(value) => Cell::F32(*value),
        FieldCell::F64(value) => Cell::F64(*value),
        FieldCell::Text(text) => Cell::Text(text),
        FieldCell::Bytes(bytes) => Cell::Bytes(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flag_is_named_and_one_without_a_name_is_not_lost() {
        assert_eq!(flag_names(0), "");
        assert_eq!(flag_names(END_ESTIMATED), END_FIELD);
        assert_eq!(flag_names(END_ESTIMATED | (1 << 7)), format!("{END_FIELD}, bit 7"));
    }
}
