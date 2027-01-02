//! A table of the Data page as columns.

use crate::columns::Room;
use crate::data::value_at;
use crate::{Column, Columns, Note, NoteKind, ProjectError, Values};
use core::ops::ControlFlow;
use eventfull_dataset::{ColumnIndex, ColumnKind, Condition, OpenDataset, StoredRows, TableSource, TableState, Values as Cells, scan};
use eventfull_store::Store;
use std::sync::Arc;
use sw_session_clock::{ClockPlace, Placement};

/// Most cells one read of a table gives.
pub const TABLE_CELLS_MAX: u64 = 1 << 28;

/// A table open to read.
pub struct Table {
    source: Box<StoredRows>,
    placement: Arc<Placement>,
    notes: Vec<Note>,
}

impl core::fmt::Debug for Table {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Table")
            .field("rows", &self.rows())
            .field("notes", &self.notes)
            .finish_non_exhaustive()
    }
}

impl Table {
    pub(crate) fn open(store: &Store, placement: &Arc<Placement>, path: &str) -> Result<Self, ProjectError> {
        value_at(store, path)?;
        let OpenDataset::Table(source) = eventfull_dataset::open(store, path)? else {
            return Err(ProjectError::Refused(format!("{path:?} is a grid, no table")));
        };
        let unfinished = match source.state() {
            TableState::Finished => None,
            TableState::Growing => Some("rows are still added to the table"),
            TableState::EndedEarly => Some("the table ended early: its writer went away"),
        };
        let notes = unfinished.map(|text| Note::new(NoteKind::Unfinished, text)).into_iter().collect();
        Ok(Self { source, placement: Arc::clone(placement), notes })
    }

    /// How many rows it has.
    pub fn rows(&self) -> u64 {
        self.source.row_count().get()
    }

    /// The names and units of its columns, from the left.
    pub fn names(&self) -> Vec<(String, String)> {
        let columns = self.source.columns().into_iter();
        columns.map(|column| (column.name.clone(), column.unit.symbol().to_owned())).collect()
    }

    /// What holds for all of it.
    pub fn conditions(&self) -> Vec<Condition> {
        self.source.conditions().iter().cloned().collect()
    }

    /// What a caller has to know of it.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The columns `names`, or every one without any.
    ///
    /// # Errors
    ///
    /// [ProjectError::Dataset] for a column it does not have or cells that do not read, [ProjectError::TooMuch] past
    /// [TABLE_CELLS_MAX].
    pub fn read(&self, names: Option<&[String]>) -> Result<Columns, ProjectError> {
        let all = self.source.columns();
        let picked = self.picked(names)?;
        let places = picked.iter().map(|at| Ok(self.place(&all.get(*at)?.kind)));
        let places: Vec<Option<ClockPlace>> = places.collect::<Result<_, ProjectError>>()?;
        let columns = picked.iter().zip(&places).map(|(at, place)| Ok(empty(all.get(*at)?, place.is_some())));
        let mut read: Vec<Column> = columns.collect::<Result<_, ProjectError>>()?;
        let (mut room, mut failed, mut rows) = (Room::default(), None, 0_usize);
        scan(&*self.source, &picked, self.source.all_rows(), |page| {
            rows = rows.saturating_add(page.len());
            for ((column, place), (_, cells)) in read.iter_mut().zip(&places).zip(page.columns()) {
                if let Err(error) = add(&mut column.values, (cells, place.unwrap_or(ClockPlace::SESSION)), &mut room) {
                    failed = Some(error);
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        })?;
        failed.map_or_else(|| Columns::new(rows, read), Err)
    }

    /// The columns `names`, or every one without any, unless they have too many cells for one read.
    fn picked(&self, names: Option<&[String]>) -> Result<Vec<ColumnIndex>, ProjectError> {
        let all = self.source.columns();
        let picked: Vec<ColumnIndex> = match names {
            Some(names) => names.iter().map(|name| all.find(name)).collect::<Result<_, _>>()?,
            None => (0..).zip(all).map(|(at, _)| ColumnIndex::new(at)).collect(),
        };
        if self.rows().saturating_mul(picked.len() as u64) > TABLE_CELLS_MAX {
            return Err(ProjectError::TooMuch { what: "cells of a table", max: TABLE_CELLS_MAX });
        }
        Ok(picked)
    }

    /// What leads the times of a column of `kind` to the calendar; none for other cells and for a clock the project does
    /// not place.
    fn place(&self, kind: &ColumnKind) -> Option<ClockPlace> {
        let ColumnKind::Time(clock) = kind else { return None };
        self.placement.place(*clock)
    }
}

/// Adds `cells`, times of a clock at `place`, to those of a column of their kind.
fn add(values: &mut Values, (cells, place): (&Cells, ClockPlace), room: &mut Room) -> Result<(), ProjectError> {
    match (values, cells) {
        (Values::F64(values), Cells::Numbers(cells)) => values.extend(cells.iter().map(|cell| (!cell.is_nan()).then_some(*cell))),
        (Values::Moment(values), Cells::Dates(cells)) => values.extend(cells.iter().map(|cell| cell.map(|date| date.raw()))),
        (Values::Moment(values) | Values::Duration(values), Cells::Times(cells)) => {
            values.extend(cells.iter().map(|cell| cell.map(|tick| place.to_session(tick).0)));
        }
        (Values::Text(values), Cells::Texts(cells)) => {
            room.take(cells.iter().flatten().fold(0, |sum, text| sum.saturating_add(text.len())))?;
            values.extend(cells.iter().cloned());
        }
        _ => return Err(ProjectError::Damaged("a column of the table holds cells of another kind".to_owned())),
    }
    Ok(())
}

/// The column `of` without a cell; `placed` where the project knows when its clock counted.
fn empty(of: &eventfull_dataset::Column, placed: bool) -> Column {
    let (values, about) = match of.kind {
        ColumnKind::Number { .. } => (Values::F64(Vec::new()), ""),
        ColumnKind::Date => (Values::Moment(Vec::new()), ""),
        ColumnKind::Time(_) if placed => (Values::Moment(Vec::new()), "Times of a recording"),
        ColumnKind::Time(_) => (
            Values::Duration(Vec::new()),
            "Times of a recording, from the start of its clock: nothing says when that was",
        ),
        ColumnKind::Text | ColumnKind::Choice(_) => (Values::Text(Vec::new()), ""),
    };
    Column {
        name: of.name.clone(),
        unit: of.unit.symbol().to_owned(),
        about: about.to_owned(),
        values,
    }
}
