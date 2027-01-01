//! The events of a span of a track as columns.

use crate::columns::{FieldCells, Room};
use crate::notes::{Gap, Note, gap, shared};
use crate::{Column, Columns, NoteKind, ProjectError, Span, Track, TrackKind, Values};
use eventfull_core::ChainRef;
use std::sync::Arc;
use sw_capture::{END_ESTIMATED, Tick, TickSpan, Ticks};
use sw_reader::{ALL_TIME, ItemDecoder, PlacedItem, TrackReader, TrackSource};
use ww_si::Index;
use ww_tape::{Ends, EventsDef, TrackKindOwned};

/// Most events one read gives.
pub const EVENTS_MAX: usize = 1 << 24;
/// Most events of a track that may have come late: they are held in memory while the others are read.
pub const LATE_MAX: usize = 1 << 20;
/// An event that ends after this tick has no end yet.
const NO_END: i64 = i64::MAX / 2;
/// The columns every event has, before those of its fields.
const OWN: [&str; 4] = ["start", "duration", "end_estimated", "payload"];

/// The events that start in a span, in order of start.
#[derive(Clone, Debug)]
pub struct Events {
    columns: Columns,
    gaps: Vec<Gap>,
    notes: Vec<Note>,
}

impl Events {
    /// A row for each: `start` from the start of the run, `duration`, missing for one still open, then a column for each
    /// field of their type.
    pub fn columns(&self) -> &Columns {
        &self.columns
    }

    /// The stretches of the span nothing was recorded over.
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// What a caller has to know of them.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }
}

/// Reads the events of `track` that start in `span`.
pub(crate) fn read(track: &Track, span: Span) -> Result<Events, ProjectError> {
    let source = source(track)?;
    let (shift, origin) = track.place()?;
    let ticks = span.ticks(origin)?;
    let reader = reader(track, &source, shift)?;
    let unfinished = track.unfinished(span, reader.last_final()?, origin)?;
    let table = decoded(track, &reader, (ticks, origin))?;
    let gaps = gaps(track, (ticks, shift, origin), &table.start);
    let mut notes: Vec<Note> = damage(&source, track).into_iter().collect();
    notes.extend(unfinished);
    notes.extend(table.undecoded());
    notes.extend(Note::of_gaps(&gaps, track.name()));
    Ok(Events { columns: table.finish()?, gaps, notes })
}

/// The events `reader` has of `track` in `ticks`, decoded, their times from `origin`.
fn decoded(track: &Track, reader: &TrackReader<'_>, (ticks, origin): (TickSpan, Tick)) -> Result<Table, ProjectError> {
    let range = ticks.start()..ticks.end();
    if reader.count(&range)?.get() > EVENTS_MAX as u64 {
        return Err(ProjectError::TooMuch { what: "events", max: EVENTS_MAX as u64 });
    }
    let described = track.shared().store().described(track.run.id())?;
    let decoder = ItemDecoder::stored(&track.def, &described.bundles, &track.shared().describers)?;
    let mut table = Table::new(&decoder, track, origin);
    for item in reader.items(&range)? {
        table.push(&decoder, item?)?;
    }
    Ok(table)
}

/// When the first event of `track` starts; none without any.
pub(crate) fn first(track: &Track) -> Result<Option<Tick>, ProjectError> {
    let source = source(track)?;
    // a track of a run that goes on may hold nothing yet
    let Some(reader) = TrackReader::open(&source, track.id(), track.shift()?, LATE_MAX)? else {
        return Ok(None);
    };
    let first = reader.items(&ALL_TIME)?.next().transpose()?;
    Ok(first.map(|item| item.start))
}

/// Where the events of `track` are read from: the file's chunks, and for an unfinished run what its log holds after them.
fn source(track: &Track) -> Result<TrackSource, ProjectError> {
    if track.kind() != TrackKind::Events {
        return Err(ProjectError::Refused(format!("the track {:?} holds no events: read its samples", track.name())));
    }
    let (store, (run, _)) = (track.shared().store(), track.key());
    // a bank of signals is read as the project holds it, also while it is written
    if track.is_open()
        && !matches!(track.def.kind, TrackKindOwned::Levels(_))
        && let Some(run) = store.snapshot()?.runs.remove(&run)
    {
        return Ok(TrackSource::Written { run, cache: Arc::clone(store.cache()) });
    }
    let held = store.read_relations(run)?;
    let own = [ChainRef::Shared, ChainRef::Stream(track.id())];
    if let Some((_, why)) = held.run().failed.iter().find(|(chain, _)| own.contains(chain)) {
        return Err(ProjectError::Damaged(format!("the events of the run did not read: {why}")));
    }
    if held.run().missing.iter().any(|chain| own.contains(chain)) {
        return Err(ProjectError::Damaged("the part of the project with the events of the run is missing".to_owned()));
    }
    Ok(TrackSource::Stored { run, held: Box::new(held) })
}

fn reader<'s>(track: &Track, source: &'s TrackSource, shift: Ticks) -> Result<TrackReader<'s>, ProjectError> {
    let nothing = || {
        let name = track.name();
        if track.is_open() {
            ProjectError::Unfinished(format!("the run holds nothing of the track {name:?} yet"))
        } else {
            ProjectError::Damaged(format!("the run lost its track {name:?}"))
        }
    };
    TrackReader::open(source, track.id(), shift, LATE_MAX)?.ok_or_else(nothing)
}

/// The note of damaged bytes where the events lie: what they held, and when, is not known.
fn damage(source: &TrackSource, track: &Track) -> Option<Note> {
    let TrackSource::Stored { held, .. } = source else { return None };
    let late = held.backfill().map_or(0, |run| run.events.damage().len());
    let count = held.run().chain_of(track.id()).damage().len().saturating_add(late);
    let text = format!("{count} damaged parts of the run: events may be lost");
    (count > 0).then(|| Note::new(NoteKind::Damage, text))
}

/// The stretches of `ticks` over which nothing of `track` was recorded or its events were dropped; `starts` are those of
/// the events read.
fn gaps(track: &Track, (ticks, shift, origin): (TickSpan, Ticks, Tick), starts: &[Option<i64>]) -> Vec<Gap> {
    let (store, (run, id)) = (track.shared().store(), track.key());
    let mut stretches = store.gaps(run, id);
    stretches.extend(store.evicted(run, id).into_iter().map(|dropped| dropped.span));
    let open = store.open_gap(run, id).and_then(|from| TickSpan::new(from, Tick(i64::MAX)));
    // an open gap has no end to tell but the span's
    stretches.extend(open.filter(|_| ticks.end() < Tick(i64::MAX)));
    stretches.sort_by_key(|stretch| stretch.start());
    let placed = stretches.into_iter().filter_map(|stretch| {
        let at = |tick: Tick| Tick(tick.0.saturating_add(shift.0));
        shared(TickSpan::new(at(stretch.start()), at(stretch.end()))?, ticks)
    });
    let before = |tick: Tick| starts.partition_point(|start| start.is_some_and(|start| start < tick.0.saturating_sub(origin.0)));
    placed.map(|stretch| gap(Index::new(before(stretch.start) as u64), stretch, origin)).collect()
}

/// The columns of events, filled one by one.
struct Table {
    origin: Tick,
    start: Vec<Option<i64>>,
    duration: Vec<Option<i64>>,
    /// Whether each end was estimated, where the track tells.
    estimated: Option<Vec<Option<bool>>>,
    /// The bytes of the events that do not decode.
    payload: Vec<Option<Vec<u8>>>,
    fields: sw_reader::ItemColumns,
    cells: Vec<FieldCells>,
    room: Room,
}

impl Table {
    fn new(decoder: &ItemDecoder, track: &Track, origin: Tick) -> Self {
        let fields = decoder.fields();
        let tells_ends = matches!(&track.def.kind, TrackKindOwned::Events(EventsDef { ends: Ends::Spans, flags: true }));
        Self {
            origin,
            start: Vec::new(),
            duration: Vec::new(),
            estimated: tells_ends.then(Vec::new),
            payload: Vec::new(),
            cells: fields.columns().iter().cloned().map(FieldCells::new).collect(),
            fields,
            room: Room::default(),
        }
    }

    fn push(&mut self, decoder: &ItemDecoder, item: PlacedItem) -> Result<(), ProjectError> {
        // a read that counted fewer: a run whose writer goes on
        if self.start.len() >= EVENTS_MAX {
            return Err(ProjectError::TooMuch { what: "events", max: EVENTS_MAX as u64 });
        }
        let (cells, is_decoded) = {
            let value = decoder.decode(&item);
            (self.fields.cells(&value), value.is_decoded())
        };
        if cells.len() != self.cells.len() {
            return Err(ProjectError::Damaged("an event has other fields than its type".to_owned()));
        }
        for (column, cell) in self.cells.iter_mut().zip(cells) {
            column.push(cell, &mut self.room)?;
        }
        self.start.push(Some(item.start.0.saturating_sub(self.origin.0)));
        self.duration.push((item.end.0 <= NO_END).then(|| item.end.0.saturating_sub(item.start.0)));
        if let Some(estimated) = &mut self.estimated {
            estimated.push(Some(item.flags & END_ESTIMATED != 0));
        }
        if !is_decoded {
            self.room.take(item.payload.len())?;
        }
        self.payload.push((!is_decoded).then_some(item.payload));
        Ok(())
    }

    /// The note of events that do not decode by their type; none for a track whose events have no type.
    fn undecoded(&self) -> Option<Note> {
        let count = self.payload.iter().filter(|bytes| bytes.is_some()).count();
        let text = format!("{count} events do not decode by their type: their bytes are in the column payload");
        (count > 0 && !self.cells.is_empty()).then(|| Note::new(NoteKind::Damage, text))
    }

    fn finish(self) -> Result<Columns, ProjectError> {
        let rows = self.start.len();
        let own = |name: &str, about: &str, values| Column {
            name: name.to_owned(),
            unit: String::new(),
            about: about.to_owned(),
            values,
        };
        let [start, duration, end_estimated, payload] = OWN;
        let mut all = vec![
            own(start, "When it starts, from the start of the run", Values::Duration(self.start)),
            own(duration, "How long it lasts; missing for one still open", Values::Duration(self.duration)),
        ];
        let about = "Whether its end was estimated, not measured";
        all.extend(self.estimated.map(|cells| own(end_estimated, about, Values::Bool(cells))));
        let has_payload = self.cells.is_empty() || self.payload.iter().any(Option::is_some);
        for column in self.cells {
            let name = column.name();
            let name = if OWN.contains(&name) {
                format!("field.{name}")
            } else {
                name.to_owned()
            };
            all.push(column.finish(name));
        }
        if has_payload {
            all.push(own(payload, "The bytes of an event that does not decode", Values::Bytes(self.payload)));
        }
        Columns::new(rows, all)
    }
}
