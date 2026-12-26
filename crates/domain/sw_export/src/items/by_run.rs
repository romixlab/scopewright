//! The items of a lane with its runs apart (FILE-20): a table for each run, whose times count from the start of the run.
//!
//! The columns are those of the Python package: the start, the end, whether the end was estimated, a column per field,
//! and the bytes of an item that does not decode.

use super::{Has, Known, RAW_BYTES_MAX, UNKNOWN_TYPE, causes, cell, defined, end, kind};
use crate::lane::{self, LaneEntry, LaneItem, LaneReader};
use crate::opened::Sources;
use crate::{OpenError, Origin, about};
use eventfull_export_arrow::RUN_FACT;
use eventfull_export_host::api::{
    ColumnOwned, DataOwned, FactOwned, Kind, LossKind, LossOwned, Place, Role, ScalarOwned, ShapeOwned, TrackOwned,
};
use eventfull_export_host::{Cell, RowError, Rows, Source, SourceError};
use eventfull_store::describe::Described;
use std::sync::Arc;
use sw_capture::{Captures, END_ESTIMATED, RunId, Tick, TickSpan, TrackId};
use sw_describe::Describers;
use sw_reader::{FieldColumn, ItemColumns, ItemDecoder, PlacedItem};
use sw_session_api::{ExportRefused, ItemsExport};
use ww_tape::{Ends, EventsDef, TrackDefOwned, TrackKindOwned};

/// Whether the end of an item was estimated.
const ESTIMATED: &str = "end_estimated";
/// The bytes of an item that does not decode.
const PAYLOAD: &str = "payload";
/// The names of the columns that are no field. A field of such a name gets [FIELD] before it.
const OWN: [&str; 4] = ["start", "duration", ESTIMATED, PAYLOAD];
/// Before the name of a field that is also one of [OWN].
const FIELD: &str = "field.";

/// The runs that show items of what `asked` names, a source each, in time's order. Where none does, the newest run with no
/// item: a file of nothing has its columns too.
pub(super) fn open(captures: &Captures, asked: &ItemsExport, origin: &Origin, describers: &Describers) -> Result<Sources, OpenError> {
    let track = asked.track.track;
    let span = about::span(asked.span)?;
    let defined = defined(captures, track)?;
    let (newest, ..) = defined.first().ok_or(OpenError::Refused(ExportRefused::WrongTrack))?;
    let mut shown = lane::run_spans(captures, track, span).map_err(OpenError::Lane)?;
    if shown.is_empty() {
        shown.push((*newest, span.unwrap_or(TickSpan::instant(Tick(0)))));
    }
    let lane = Lane { captures, track, span, defined: &defined, origin, describers };
    shown.into_iter().map(|shown| Ok(Box::new(lane.of_run(shown)?) as Box<dyn Source>)).collect()
}

/// A lane whose runs are read apart.
struct Lane<'a> {
    captures: &'a Captures,
    track: TrackId,
    /// What is asked of it; all for `None`.
    span: Option<TickSpan>,
    /// The runs that define the track, the newest first.
    defined: &'a [(RunId, TrackDefOwned, Arc<Described>)],
    origin: &'a Origin,
    describers: &'a Describers,
}

impl Lane<'_> {
    /// The items of `run`, which the lane shows over `shows`.
    fn of_run(&self, (run, shows): (RunId, TickSpan)) -> Result<RunItems, OpenError> {
        let (def, decoder, unread) = self.decoder(run)?;
        let known = Known::of(self.read(shows)?, Some((run, shows)))?;
        let origin = self.origin.of_run(run);
        let clock = about::run_clock(self.captures, origin.run(run), known.first.unwrap_or(shows.start().0))?;
        let name = about::name(self.captures, self.track, def);
        let mut facts = about::facts(core::slice::from_ref(&name), self.span, &origin);
        facts.extend(known.facts());
        facts.extend(known.each());
        facts.extend(unread.map(|why| about::text("Fields", &format!("{UNKNOWN_TYPE} {why}"))));
        facts.extend(origin.run(run).map(|run| about::text(RUN_FACT, run.name())));
        let fields = decoder.fields();
        let has = Columns::of(def);
        let columns = has.columns(fields.columns());
        let shape = ShapeOwned::Table { columns: columns.clone(), rows: None };
        Ok(RunItems {
            track: TrackOwned { name, source: origin.source(def), clock, facts, shape },
            run,
            lane: self.read(shows)?,
            decoder,
            fields,
            has,
            large: known.large,
            rows: Rows::new(&columns),
        })
    }

    /// How `run` defines the track, what decodes its items, and why they stay bytes where they do. A run that does not
    /// define it has the newest definition.
    fn decoder(&self, run: RunId) -> Result<(&TrackDefOwned, ItemDecoder, Option<String>), OpenError> {
        let Some((_, def, described)) = self.defined.iter().find(|(id, ..)| *id == run) else {
            let (_, newest, _) = self.defined.first().ok_or(OpenError::Refused(ExportRefused::WrongTrack))?;
            return Ok((newest, ItemDecoder::untyped(), Some("The run does not define it.".to_owned())));
        };
        Ok(match ItemDecoder::stored(def, &described.bundles, self.describers) {
            Ok(decoder) => (def, decoder, None),
            Err(error) => (def, ItemDecoder::untyped(), Some(causes(&error))),
        })
    }

    /// Reads the lane where a run `shows`.
    fn read(&self, shows: TickSpan) -> Result<LaneReader, OpenError> {
        // an instant at the end of what a run shows lies past it
        let end = Tick(shows.end().0.saturating_add(1));
        let end = self.span.map_or(end, |span| end.min(span.end())).max(shows.end());
        let wide = TickSpan::new(shows.start(), end).unwrap_or(shows);
        lane::lane(self.captures, self.track, Some(wide)).map_err(OpenError::Lane)
    }
}

impl Known {
    /// The first stretches not recorded, each with when it starts and ends.
    fn each(&self) -> impl Iterator<Item = FactOwned> + '_ {
        self.told.iter().enumerate().flat_map(|(at, (from, to))| {
            let fact = |edge: &str, tick: i64| about::fact(&format!("Not recorded {} {edge}", at + 1), ScalarOwned::Time(tick));
            [fact("from", *from), fact("to", *to)]
        })
    }
}

/// Which columns the items of a run have besides their start, their fields and their bytes.
#[derive(Clone, Copy)]
struct Columns {
    ends: bool,
    /// Whether an end can be estimated.
    estimated: bool,
}

impl Columns {
    fn of(def: &TrackDefOwned) -> Self {
        let estimated = matches!(&def.kind, TrackKindOwned::Events(EventsDef { ends: Ends::Spans, flags: true }));
        Self { ends: Has::of(def).ends, estimated }
    }

    /// The columns of the table, with the fields `fields`.
    fn columns(self, fields: &[FieldColumn]) -> Vec<ColumnOwned> {
        let own = |name: &str, description: &str, role, kind| ColumnOwned {
            name: name.to_owned(),
            unit: String::new(),
            description: description.to_owned(),
            role,
            kind,
        };
        let mut columns = vec![own("start", "When it starts, from the start of the run", Role::Start, Kind::Time)];
        if self.ends {
            let about = "How long it lasts; missing for one still open";
            columns.push(own("end", about, Role::End, Kind::Time));
        }
        if self.estimated {
            let about = "Whether its end was estimated, not measured";
            columns.push(own(ESTIMATED, about, Role::Value, Kind::Bool));
        }
        columns.extend(fields.iter().map(|field| ColumnOwned {
            name: name_of(&field.name),
            unit: field.unit.clone(),
            description: field.about.clone(),
            role: Role::Value,
            kind: kind(field.kind),
        }));
        let bytes = Kind::Bytes { bytes_max: None };
        columns.push(own(PAYLOAD, "The bytes of an event that does not decode", Role::Value, bytes));
        columns
    }

    /// The row of `item` with the cells `fields`, in the order of [Self::columns].
    fn row<'a>(self, item: &PlacedItem, fields: impl Iterator<Item = Cell<'a>>, payload: Cell<'a>) -> Vec<Cell<'a>> {
        let mut row = vec![Cell::Time(item.start.0)];
        if self.ends {
            row.push(TickSpan::new(item.start, item.end).map_or(Cell::NotRecorded, end));
        }
        if self.estimated {
            row.push(Cell::Bool(item.flags & END_ESTIMATED != 0));
        }
        row.extend(fields);
        row.push(payload);
        row
    }
}

/// The name of the column of the field `field`.
fn name_of(field: &str) -> String {
    if OWN.contains(&field) {
        format!("{FIELD}{field}")
    } else {
        field.to_owned()
    }
}

/// The items one run shows on a lane, read in pieces.
struct RunItems {
    track: TrackOwned,
    run: RunId,
    lane: LaneReader,
    decoder: ItemDecoder,
    fields: ItemColumns,
    has: Columns,
    /// Items of more than [RAW_BYTES_MAX].
    large: u64,
    /// The block being filled.
    rows: Rows,
}

impl Source for RunItems {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        while !self.rows.is_full() {
            match self.lane.next_entry()? {
                Some(LaneEntry::Item(item)) if item.run == self.run => self.add(item)?,
                Some(_) => {}
                None => break,
            }
        }
        Ok(self.rows.take())
    }

    fn losses(&self) -> Vec<LossOwned> {
        let text = format!(
            "Events of more than {RAW_BYTES_MAX} bytes are cut where their row is too large: {} here.",
            self.large
        );
        let loss = LossOwned { place: Place::Track(0), kind: LossKind::Cut, text };
        if self.large == 0 { Vec::new() } else { vec![loss] }
    }
}

impl RunItems {
    /// Adds the row of `item`. One too large for a row has the start of its bytes in place of its fields.
    fn add(&mut self, item: LaneItem) -> Result<(), SourceError> {
        let item = PlacedItem {
            start: item.span.start(),
            end: item.span.end(),
            nth: 0,
            lasting: None,
            flags: item.flags,
            payload: item.payload,
            scale: None,
        };
        let value = self.decoder.decode(&item);
        let cells = self.fields.cells(&value);
        let payload = if value.is_decoded() {
            Cell::Empty
        } else {
            Cell::Bytes(&item.payload)
        };
        match self.rows.push(&self.has.row(&item, cells.iter().map(cell), payload)) {
            Err(RowError::TooLarge { .. }) => {}
            pushed => return Ok(pushed?),
        }
        let kept = item.payload.get(..RAW_BYTES_MAX).unwrap_or(&item.payload);
        let none = cells.iter().map(|_| Cell::Empty);
        Ok(self.rows.push(&self.has.row(&item, none, Cell::Bytes(kept)))?)
    }
}
