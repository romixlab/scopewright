//! The rows of a track copied into a table.

use crate::asked::place_of;
use crate::columns::{Lost, Taken, time};
use crate::error::failed;
use eventfull_core::ClockKey;
use eventfull_time::TickSpan;
use sw_data::import::{ImportError, SinkError, TableSink as _, put};
use sw_data::tables::StoreSink;
use sw_data_api::DeriveWhatOwned;
use sw_export::api::{CellsOwned, ColumnOwned, DataOwned, Kind, Role, ShapeOwned};
use sw_export::{Cell, Opened};
use sw_imports::GoOn;
use ww_si::Ppm;

/// The columns of a table of items besides its fields.
struct Beside {
    /// When an item starts and ends, and its flags.
    kept: Vec<usize>,
    /// The item in one line.
    text: usize,
    /// The bytes of one whose fields are not in the columns.
    raw: usize,
}

/// The columns of `opened`; none for a source that is no table.
pub(crate) fn columns_of(opened: &Opened) -> &[ColumnOwned] {
    match &opened.source().track().shape {
        ShapeOwned::Table { columns, .. } => columns,
        _ => &[],
    }
}

/// How many rows `opened` gives, where it knows that.
fn rows_of(opened: &Opened) -> Option<u64> {
    match &opened.source().track().shape {
        ShapeOwned::Table { rows, .. } => *rows,
        _ => None,
    }
}

/// What the columns of `opened`, a table of items, are besides its fields.
fn beside(opened: &Opened) -> Beside {
    let (columns, fields) = (columns_of(opened), opened.fields());
    let text = columns.iter().take_while(|column| column.role != Role::Value).count();
    let past = columns.len().saturating_sub(1);
    let first = if fields.is_empty() { past } else { fields.start };
    Beside {
        kept: (0..first).filter(|at| *at != text).collect(),
        text,
        raw: past,
    }
}

/// The columns of `opened` that the table `what` has, and that of the bytes of an item that has none of the fields.
fn chosen(opened: &Opened, what: &DeriveWhatOwned) -> Result<(Vec<usize>, Option<usize>), ImportError> {
    let DeriveWhatOwned::Events { fields: asked } = what else {
        return Ok(((0..columns_of(opened).len()).collect(), None));
    };
    let beside = beside(opened);
    let (mut places, fields) = (beside.kept, opened.fields());
    if fields.is_empty() {
        // nobody knows the fields: the line and the bytes are all there is
        places.extend([beside.text, beside.raw]);
        return Ok((places, None));
    }
    let of_fields = columns_of(opened).get(fields.clone()).unwrap_or_default();
    if asked.is_empty() {
        places.extend(fields);
    } else {
        for name in asked.iter() {
            let at = fields.start + place_of(of_fields, name).map_err(failed)?;
            if !places.contains(&at) {
                places.push(at);
            }
        }
    }
    Ok((places, Some(beside.raw)))
}

/// How far the rows of a table are: by their times over the span, else by their number.
#[derive(Clone, Copy)]
pub(crate) struct Along {
    span: Option<TickSpan>,
    rows: Option<u64>,
}

impl Along {
    /// Of `opened`, whose rows are those over `span`.
    pub(crate) fn of(opened: &Opened, span: Option<TickSpan>) -> Self {
        Self { span, rows: rows_of(opened) }
    }

    /// The part that is done once `block` is written, the last of `rows` rows.
    fn done(self, opened: &Opened, block: &[CellsOwned], (in_block, rows): (usize, u64)) -> Option<Ppm<u32>> {
        let share = |done: i128, all: i128| u32::try_from((done.clamp(0, all) * 1_000_000).checked_div(all)?).ok().map(Ppm::new);
        if let Some(all) = self.rows {
            return share(rows.into(), all.into());
        }
        let is_timed = columns_of(opened).first().is_some_and(|column| column.kind == Kind::Time);
        let last = time(Cell::of(Kind::Time, block.first().filter(|_| is_timed)?, in_block.checked_sub(1)?))?;
        let (from, to) = (i128::from(self.span?.start().0), i128::from(self.span?.end().0));
        share(i128::from(last.0) - from, to - from)
    }
}

/// Reads the blocks of `opened` one after the other; `each` is given one with the number of its rows. It gives the number of
/// all rows, and ends with [ImportError::Cancelled] once `go` says so.
pub(crate) fn read(
    opened: &mut Opened,
    along: Along,
    go: GoOn<'_>,
    each: &mut dyn FnMut(&[CellsOwned], usize) -> Result<(), ImportError>,
) -> Result<u64, ImportError> {
    let mut rows = 0_u64;
    let mut done = None;
    loop {
        if go(done).is_break() {
            return Err(ImportError::Cancelled);
        }
        let Some(data) = opened.source_mut().next().map_err(failed)? else {
            return Ok(rows);
        };
        let DataOwned::Table(block) = data else { continue };
        let in_block = block.first().map_or(0, |cells| cells.values.len());
        each(&block, in_block)?;
        rows = rows.saturating_add(in_block as u64);
        done = along.done(opened, &block, (in_block, rows)).or(done);
    }
}

/// Copies the columns of `opened` that `what` has into `sink`, with times on `clock`.
pub(crate) fn copy(
    (opened, along): (&mut Opened, Along),
    what: &DeriveWhatOwned,
    clock: ClockKey,
    sink: &mut StoreSink,
    go: GoOn<'_>,
) -> Result<(), ImportError> {
    let (places, raw) = chosen(opened, what)?;
    let refused = |error| ImportError::Sink(SinkError::Refused(error));
    let taken = Taken::of(columns_of(opened), &places, clock).map_err(refused)?;
    sink.begin(&taken.columns).map_err(ImportError::Sink)?;
    let (mut lost, mut untold) = (Lost::default(), 0_u64);
    read(opened, along, go, &mut |block, rows| {
        if let Some(bytes) = raw.and_then(|at| block.get(at)) {
            let is_there = |row: &usize| matches!(Cell::of(Kind::Bytes { bytes_max: None }, bytes, *row), Cell::Bytes(_));
            untold += (0..rows).filter(is_there).count() as u64;
        }
        put(sink, taken.cells(block, rows, &mut lost)).map_err(ImportError::Sink)
    })?;
    let said = [
        (
            untold,
            "events are of another type than the columns: a field of theirs without a column is left out",
        ),
        (lost.rounded, "whole numbers are too large to be exact here and are rounded"),
        (lost.cut, "texts are too long for a cell and are cut"),
    ];
    for (count, what) in said.into_iter().filter(|(count, _)| *count > 0) {
        sink.say(format!("{count} {what}."));
    }
    for loss in opened.source().losses() {
        sink.say(loss.text);
    }
    Ok(())
}
