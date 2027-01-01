//! The items of a span of a track as a table: a row each, a column per field of their type (FILE-17).
//!
//! The columns come from the definition of the items' type, before any item is read. An item that does not decode keeps
//! its row, with its bytes. A stretch nobody recorded is no row; the facts of the track count them.

mod by_run;
mod uncertain;

use crate::lane::{self, LaneEntry, LaneItem, LaneReader};
use crate::{OpenError, Opened, Origin, about};
use core::error::Error;
use eventfull_export_host::api::{
    ColumnOwned, DataOwned, FactOwned, Kind, LossKind, LossOwned, Place, Role, ScalarOwned, ShapeOwned, TrackOwned,
};
use eventfull_export_host::{Cell, ROW_BYTES_MAX, RowError, Rows, Source, SourceError};
use eventfull_store::describe::{Described, track_def_id};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::{Captures, END_ESTIMATED, RunId, TickSpan};
use sw_describe::Describers;
use sw_exports_api::{ExportRefused, ItemsExport};
use sw_reader::{Accuracy, ColumnKind, END_FIELD, FieldCell, FieldColumn, ItemColumns, ItemDecoder, ItemValue, PlacedItem};
use ww_tape::bank::LevelsDefOwned;
use ww_tape::{Ends, EventsDef, ItemsOwned, TrackDefOwned, TrackKindOwned};

/// Half of the clock's range: no recording ends there, an item past it has not ended.
const NO_END: i64 = i64::MAX / 2;
/// Most bytes of the line of an item that does not decode: all of them are in its own column.
const RAW_LINE_BYTES_MAX: usize = 256;
/// Most bytes kept of an item whose row is too large; the rest of the row fits beside them.
const RAW_BYTES_MAX: usize = ROW_BYTES_MAX / 2;
/// Most stretches not recorded that a run names one by one; the facts count all.
const STRETCHES_TOLD_MAX: usize = 64;
/// Nanoseconds are this power of ten of a second.
const NANO: i8 = -9;
/// Why a track has no items.
const NO_ITEMS: &str = "A series holds samples, not items. Export its samples.";
/// What a file says where a run on the lane defines the items otherwise than the newest one.
const OTHER_TYPE: &str =
    "Some recordings define the items otherwise. Where a field of theirs has no column, the column Raw holds the item's bytes.";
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
    let mut defined = defined(captures, track)?.into_iter();
    let (newest, def, run) = defined.next().ok_or(OpenError::Refused(ExportRefused::WrongTrack))?;
    let span = about::span(asked.span)?;
    let lane = || lane::lane(captures, track, span).map_err(OpenError::Lane);
    let labels = [about::name(captures, track, &def)];
    let mut facts = about::facts(&labels, span, origin);
    let known = Known::of(lane()?, None)?;
    facts.extend(known.facts());
    let (decoder, unread) = match ItemDecoder::stored(&def, &run.bundles, describers) {
        Ok(decoder) => (decoder, None),
        Err(error) => (ItemDecoder::untyped(), Some(format!("{UNKNOWN_TYPE} {}", causes(&error)))),
    };
    let teller = Teller::newest(decoder);
    let unknown = unread.or_else(|| teller.fields.columns().is_empty().then(|| UNKNOWN_TYPE.to_owned()));
    facts.extend(unknown.map(|why| about::text("Fields", &why)));
    let has = Has { accuracy: teller.decoder.accuracy(), ..Has::of(&def) };
    let columns = columns(has, teller.fields.columns());
    // behind them are the uncertainty, where one is declared, and the bytes
    let past_fields = columns.len().saturating_sub(1 + usize::from(has.accuracy.is_some()));
    let fields = past_fields.saturating_sub(teller.fields.columns().len())..past_fields;
    let tellers = Tellers::new((newest, Shape::of(&def), teller), defined, describers);
    if tellers.all.iter().any(|(_, teller)| !teller.whole) {
        facts.push(about::text("Fields of older recordings", OTHER_TYPE));
    }
    let items = Items {
        track: TrackOwned {
            name: labels[0].clone(),
            source: origin.file.clone().unwrap_or_default(),
            clock: about::clock(captures),
            facts,
            // a track still recorded can have more by the time it is read
            shape: ShapeOwned::Table { columns: columns.clone(), rows: None },
        },
        rows: Rows::new(&columns),
        lane: lane()?,
        tellers,
        has,
        large: known.large,
    };
    let (captures, asked, origin, describers) = (captures.clone(), *asked, origin.clone(), describers.clone());
    let opened = Opened::of(format!("{} items", labels[0]), Box::new(items)).with_fields(fields);
    Ok(opened.with_runs(move || by_run::open(&captures, &asked, &origin, &describers)))
}

/// The runs on the lane of `track` that define it, the newest first, each with its definition and its description,
/// whose bundles define the types.
fn defined(captures: &Captures, track: TrackId) -> Result<Vec<(RunId, TrackDefOwned, Arc<Described>)>, OpenError> {
    let store = captures.store();
    let lane = store.timeline().and_then(|timeline| timeline.track(track)).map_err(OpenError::Store)?;
    let mut seen = HashSet::new();
    let runs = lane.layers.iter().rev().map(|layer| layer.run).filter(|run| seen.insert(*run));
    let defs = runs.filter_map(|id| {
        let run = store.described(id).ok()?;
        let def = run.tracks.values().find(|def| track_def_id(def) == track).cloned()?;
        Some((id, def, run))
    });
    Ok(defs.collect())
}

/// Tells the items of the runs that define them alike.
struct Teller {
    decoder: ItemDecoder,
    fields: ItemColumns,
    /// For each column of the table's fields the one of `fields` it is filled from; `None`: these items lack it.
    places: Vec<Option<usize>>,
    /// Whether each of `fields` has a column.
    whole: bool,
}

impl Teller {
    /// The teller whose fields are the table's columns.
    fn newest(decoder: ItemDecoder) -> Self {
        let fields = decoder.fields();
        Self {
            places: (0..fields.columns().len()).map(Some).collect(),
            fields,
            decoder,
            whole: true,
        }
    }

    /// The teller of items `decoder` decodes into a table with the columns `into`.
    fn other(decoder: ItemDecoder, into: &[FieldColumn]) -> Self {
        let fields = decoder.fields();
        let place = |column: &FieldColumn| fields.columns().iter().position(|own| fits(own, column));
        let places: Vec<_> = into.iter().map(place).collect();
        // an item of no known type has its bytes in the file anyway
        let whole = (0..fields.columns().len()).all(|own| places.contains(&Some(own)));
        Self { decoder, fields, places, whole }
    }
}

/// Whether the values of the column `own` can stand in the column `into`.
fn fits(own: &FieldColumn, into: &FieldColumn) -> bool {
    let kind = match (own.kind, into.kind) {
        (ColumnKind::Int { min, max }, ColumnKind::Int { min: least, max: most }) => min >= least && max <= most,
        (own, into) => own == into,
    };
    kind && own.name == into.name && own.unit == into.unit
}

/// What tells the items of a run: two runs of one shape have their items told alike.
#[derive(PartialEq)]
struct Shape {
    items: ItemsOwned,
    /// The signals of a bank, whose changes say nothing without them.
    signals: Option<LevelsDefOwned>,
}

impl Shape {
    fn of(def: &TrackDefOwned) -> Self {
        let signals = match &def.kind {
            TrackKindOwned::Levels(signals) => Some(signals.clone()),
            _ => None,
        };
        Self { items: def.items.clone(), signals }
    }
}

/// The tellers of the items of a lane: an item's bytes are read by the definition of the run it comes from.
struct Tellers {
    /// The newest run's first, each with the definition of the items it tells.
    all: Vec<(Shape, Teller)>,
    /// Which one of them tells the items of a run.
    runs: HashMap<RunId, usize>,
    /// Tells the items of a run whose definition does not read: their bytes.
    unknown: Teller,
}

impl Tellers {
    /// The teller of the newest run, and one for each definition the `older` runs have beside it.
    fn new(
        (newest, shape, teller): (RunId, Shape, Teller),
        older: impl Iterator<Item = (RunId, TrackDefOwned, Arc<Described>)>,
        describers: &Describers,
    ) -> Self {
        let into = teller.fields.columns().to_vec();
        let mut tellers = Self {
            all: vec![(shape, teller)],
            runs: HashMap::from([(newest, 0)]),
            unknown: Teller::other(ItemDecoder::untyped(), &into),
        };
        for (id, def, run) in older {
            let shape = Shape::of(&def);
            let known = tellers.all.iter().position(|(known, _)| *known == shape);
            let at = known.unwrap_or_else(|| {
                // what does not tell the items leaves their bytes, as for an unknown type
                let decoder = ItemDecoder::stored(&def, &run.bundles, describers).unwrap_or_else(|_| ItemDecoder::untyped());
                tellers.all.push((shape, Teller::other(decoder, &into)));
                tellers.all.len() - 1
            });
            tellers.runs.insert(id, at);
        }
        tellers
    }

    /// The teller of the items of `run`.
    fn of(&self, run: RunId) -> &Teller {
        let known = self.runs.get(&run).and_then(|at| self.all.get(*at));
        known.map_or(&self.unknown, |(_, teller)| teller)
    }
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
    /// The first of the stretches, at most [STRETCHES_TOLD_MAX].
    told: Vec<(i64, i64)>,
    /// Items of more than [RAW_BYTES_MAX].
    large: u64,
    /// When the first item starts.
    first: Option<i64>,
    /// Where the last stretch so far ends.
    covered: Option<i64>,
}

impl Known {
    /// Reads `lane` to its end. What is past the last item of a track still recorded is no stretch. With `only`, the items
    /// of that run count, and the stretches within its span.
    fn of(mut lane: LaneReader, only: Option<(RunId, TickSpan)>) -> Result<Self, OpenError> {
        let within = only.map_or_else(|| lane.span(), |(_, span)| span);
        let (from, to) = (within.start().0, within.end().0);
        let mut known = Self::default();
        while let Some(entry) = lane.next_entry().map_err(OpenError::Store)? {
            match entry {
                LaneEntry::Missing(span) if lane.tail() == Some(span) => {}
                LaneEntry::Missing(span) => known.missed((span.start().0.max(from), span.end().0.min(to))),
                LaneEntry::Item(item) if only.is_some_and(|(run, _)| run != item.run) => {}
                LaneEntry::Item(item) => {
                    known.first = known.first.or(Some(item.span.start().0));
                    known.large += u64::from(item.payload.len() > RAW_BYTES_MAX);
                }
            }
        }
        Ok(known)
    }

    /// Counts the stretch from `start` to `end`, where nothing was recorded; none where it is empty or has no end.
    fn missed(&mut self, (start, end): (i64, i64)) {
        if end > NO_END || end <= start {
            return;
        }
        if self.covered.is_none_or(|covered| start > covered) {
            self.stretches += 1;
            if self.told.len() < STRETCHES_TOLD_MAX {
                self.told.push((start, end));
            }
        } else if let Some(last) = self.told.last_mut().filter(|last| Some(last.1) == self.covered) {
            last.1 = last.1.max(end);
        }
        let new = self.covered.map_or(start, |covered| covered.max(start));
        self.missing += i128::from(end.saturating_sub(new).max(0));
        self.covered = Some(self.covered.map_or(end, |covered| covered.max(end)));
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
    /// An accuracy, as the newest run declares it (TL-387).
    accuracy: Option<Accuracy>,
}

impl Has {
    fn of(def: &TrackDefOwned) -> Self {
        match &def.kind {
            TrackKindOwned::Events(EventsDef { ends, flags }) => Self {
                ends: !matches!(ends, Ends::Instants),
                flags: *flags,
                accuracy: None,
            },
            TrackKindOwned::Levels(_) => Self { ends: false, flags: false, accuracy: None },
            _ => Self { ends: true, flags: false, accuracy: None },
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
    columns.extend(fields.iter().map(column));
    columns.extend(has.accuracy.map(|accuracy| uncertain::column(accuracy, fields)));
    let raw = Kind::Bytes { bytes_max: None };
    columns.push(own("Raw", "The bytes of an item whose fields are not in the columns.", Role::Value, raw));
    columns
}

/// The column of the field `field`.
fn column(field: &FieldColumn) -> ColumnOwned {
    ColumnOwned {
        name: field.name.clone(),
        unit: field.unit.clone(),
        description: field.about.clone(),
        role: Role::Value,
        kind: kind(field.kind),
    }
}

/// The columns that the fields of the items of `track` have in its table, by their definition alone: no item is read. None
/// where nothing at hand defines their type.
///
/// # Errors
///
/// [OpenError] for a track that holds no items or is not in the session.
pub fn fields(captures: &Captures, track: TrackRef, describers: &Describers) -> Result<Vec<ColumnOwned>, OpenError> {
    about::defs(captures, &[track], has_items)?;
    let newest = defined(captures, track.track)?.into_iter().next();
    let (_, def, run) = newest.ok_or(OpenError::Refused(ExportRefused::WrongTrack))?;
    let decoder = ItemDecoder::stored(&def, &run.bundles, describers).unwrap_or_else(|_untold| ItemDecoder::untyped());
    Ok(decoder.fields().columns().iter().map(column).collect())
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
    tellers: Tellers,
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
        cut_loss("Items", self.large)
    }
}

/// The loss of the rows of a table: `large` of its `what` had more than [RAW_BYTES_MAX] bytes. None where none had.
fn cut_loss(what: &str, large: u64) -> Vec<LossOwned> {
    let text = format!("{what} of more than {RAW_BYTES_MAX} bytes are cut where their row is too large: {large} here.");
    let loss = LossOwned { place: Place::Track(0), kind: LossKind::Cut, text };
    if large == 0 { Vec::new() } else { vec![loss] }
}

impl Items {
    /// Adds the row of `item`. One too large for a row has its bytes in place of its fields, and says so.
    fn add(&mut self, item: LaneItem) -> Result<(), SourceError> {
        let LaneItem { run, span, flags, payload } = item;
        let item = PlacedItem {
            start: span.start(),
            end: span.end(),
            nth: 0,
            lasting: None,
            flags,
            payload,
            scale: None,
        };
        let teller = self.tellers.of(run);
        let value = teller.decoder.decode(&item);
        let (line, flags) = (line(&value), flag_names(flags));
        let own = teller.fields.cells(&value);
        let placed = teller.places.iter().map(|place| place.and_then(|at| own.get(at)).map_or(Cell::Empty, cell));
        let raw = if value.is_decoded() && teller.whole {
            Cell::Empty
        } else {
            Cell::Bytes(&item.payload)
        };
        let uncertain = self.has.accuracy.map(|_| uncertain::cell(teller, &item));
        let row = self.has.row(span, &line, &flags, placed.chain(uncertain).collect(), raw);
        match self.rows.push(&row) {
            Err(RowError::TooLarge { .. }) => {}
            pushed => return Ok(pushed?),
        }
        let kept = item.payload.get(..RAW_BYTES_MAX).unwrap_or(&item.payload);
        let line = too_large(kept.len(), item.payload.len());
        let none = vec![Cell::Empty; teller.places.len() + usize::from(self.has.accuracy.is_some())];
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
