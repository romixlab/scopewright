//! A table of the project as a source: its rows, and what the steps found that made it (DATA-4, DATA-20).
//!
//! A cell keeps what it is: whole numbers stay whole, a missing cell is one that was not recorded, a text is a text
//! whatever it begins with. The conditions of the table go along as facts, and so does the recipe that made it.

mod findings;
mod made;

pub(crate) use findings::{check as check_findings, head as findings_head, open as open_findings};

use crate::{OpenError, Opened, Origin, about};
use core::ops::ControlFlow;
use eventfull_dataset::{
    Cell as TableCell, Column, ColumnIndex, ColumnKind, Condition, ConditionValue, DatasetError, OpenDataset, Page, Role as ColumnRole,
    RowIndex, StoredRows, TableSource as _, TableState, scan,
};
use eventfull_export_host::api::{
    ColumnOwned, DataOwned, FactOwned, Kind, LossKind, LossOwned, Place, Role, ScalarOwned, ShapeOwned, TrackOwned,
};
use eventfull_export_host::{Cell, Rows, Source, SourceError};
use eventfull_export_module::text::Wording;
use made::Facts;
use std::collections::HashMap;
use sw_api_types::{DataPathOwned, DataRoot};
use sw_capture::{Captures, ClockPlace, Tick};
use sw_exports_api::{EXPORT_COLUMNS_MAX, ExportRefused};
use ww_si::Count;
use ww_tape::Element;

/// Most rows read at a time.
const PART_ROWS_MAX: u64 = 4096;
/// Whole numbers from here on may have been rounded as they were read.
const WHOLE_END: f64 = 9_007_199_254_740_992.0;
/// What a file says of such numbers.
const ROUNDED: &str = "Whole numbers beyond 2^53 are read rounded to the nearest that a double holds.";

/// Whether the table at `path` can be exported, as far as that is known without reading its cells.
pub(crate) fn check(captures: &Captures, path: &DataPathOwned) -> Result<(), OpenError> {
    table_at(captures, path).map(|_| ())
}

/// The table at `path` without its cells, as a question about its format takes it.
pub(crate) fn head(captures: &Captures, path: &DataPathOwned) -> Result<TrackOwned, OpenError> {
    let table = table_at(captures, path)?;
    let columns = Columns::of(captures, &table, &HashMap::new());
    Ok(track(captures, (path, String::new()), columns.told, (table.row_count().get(), Vec::new())))
}

/// The rows of the table at `path`, which comes from `origin`.
pub(crate) fn open(captures: &Captures, path: &DataPathOwned, origin: &Origin) -> Result<Opened, OpenError> {
    let table = table_at(captures, path)?;
    let columns = Columns::of(captures, &table, &numbers(&table)?);
    // rows that come while it is written are of the next export
    let end = table.row_count().get();
    let mut facts = Facts::begin(origin, path);
    facts.add(about::fact("Rows", ScalarOwned::Int(i128::from(end))));
    facts.add_all(state(table.state()));
    facts.add_all(table.conditions().iter().map(condition));
    facts.add_recipe(captures.store(), path, table.columns())?;
    let losses = columns.losses();
    let rows = TableRows {
        rows: Rows::new(&columns.told),
        track: track(captures, (path, source(origin)), columns.told, (end, facts.end(origin))),
        places: table.columns().places(),
        has_dates: columns.reads.iter().any(|reads| matches!(reads, Reads::Date)),
        reads: columns.reads,
        table,
        part: None,
        part_rows: PART_ROWS_MAX,
        next: 0,
        end,
        losses,
    };
    Ok(Opened::of(name(path), Box::new(rows)))
}

/// The table at `path` of the project. Refused where none lies there.
fn table_at(captures: &Captures, path: &DataPathOwned) -> Result<Box<StoredRows>, OpenError> {
    let (store, path) = (captures.store(), path.0.as_str());
    let no_table = || OpenError::Refused(ExportRefused::NoTable);
    if !matches!(DataRoot::split(path), Some((DataRoot::Data, _))) {
        return Err(no_table());
    }
    let value = store.path_value(path).ok_or_else(no_table)?;
    if sw_recipes::is_recipe(&value) {
        return Err(no_table());
    }
    let OpenDataset::Table(table) = eventfull_dataset::open(store, path)? else {
        return Err(no_table());
    };
    if table.columns().len() > EXPORT_COLUMNS_MAX {
        let max = Count::new(u32::try_from(EXPORT_COLUMNS_MAX).unwrap_or(u32::MAX));
        return Err(OpenError::Refused(ExportRefused::TooWide { max }));
    }
    Ok(table)
}

/// What the table at `path` is called: its path without the folder of all tables.
fn name(path: &DataPathOwned) -> String {
    let path = path.0.as_str();
    DataRoot::split(path).map_or(path, |(_, name)| name).to_owned()
}

/// What a table was made from, where its file says so.
fn source(origin: &Origin) -> String {
    origin.file.clone().unwrap_or_default()
}

/// The table of `columns` at `path`, read from `source`, with the count of its rows and its facts.
fn track(
    captures: &Captures,
    (path, source): (&DataPathOwned, String),
    columns: Vec<ColumnOwned>,
    (rows, facts): (u64, Vec<FactOwned>),
) -> TrackOwned {
    TrackOwned {
        name: name(path),
        source,
        clock: about::clock(captures),
        facts,
        shape: ShapeOwned::Table { columns, rows: Some(rows) },
    }
}

/// That more rows may come, or that some never did.
fn state(state: TableState) -> Option<FactOwned> {
    match state {
        TableState::Growing => Some(about::text("State", "Still being written: these are the rows until now")),
        TableState::EndedEarly => Some(about::text("State", "Whoever wrote it went away in the middle: these are the rows until then")),
        TableState::Finished => None,
    }
}

/// What `condition` holds for the whole table.
fn condition(condition: &Condition) -> FactOwned {
    let (value, unit) = match &condition.value {
        ConditionValue::Number { value, unit } => (ScalarOwned::F64(*value), unit.symbol()),
        ConditionValue::Text(text) => (ScalarOwned::Text(text.clone()), ""),
    };
    FactOwned {
        name: format!("Condition {}", condition.name),
        value,
        unit: unit.to_owned(),
    }
}

/// What the numbers of a column are that is not stored as doubles.
#[derive(Debug, Clone, Copy)]
struct Numbers {
    /// Every one is whole.
    are_whole: bool,
    /// Every one is a single-precision number.
    are_single: bool,
    least: f64,
    most: f64,
}

impl Numbers {
    const NONE: Self = Self { are_whole: true, are_single: true, least: 0.0, most: 0.0 };

    fn add(&mut self, value: f64) {
        self.are_whole &= value.fract() == 0.0;
        self.are_single &= f64::from(single(value)) == value;
        self.least = self.least.min(value);
        self.most = self.most.max(value);
    }

    /// Whether some may have been rounded as they were read.
    fn may_be_rounded(&self) -> bool {
        self.are_whole && (self.least <= -WHOLE_END || self.most >= WHOLE_END)
    }
}

/// The nearest single-precision number.
const fn single(value: f64) -> f32 {
    value as f32
}

/// The whole number that `value` is.
const fn whole(value: f64) -> i128 {
    value as i128
}

/// What the numbers of each column of `table` are that is not stored as doubles: a scale can make fractions of stored
/// whole numbers, and nothing but the cells says so.
fn numbers(table: &StoredRows) -> Result<HashMap<ColumnIndex, Numbers>, OpenError> {
    let columns = table.columns();
    let is_asked = |(_, column): &(ColumnIndex, &Column)| matches!(column.kind, ColumnKind::Number { stored } if stored != Element::F64);
    let asked: Vec<ColumnIndex> = columns.places().into_iter().zip(columns.iter()).filter(is_asked).map(|(at, _)| at).collect();
    let mut found: HashMap<ColumnIndex, Numbers> = asked.iter().map(|at| (*at, Numbers::NONE)).collect();
    if asked.is_empty() {
        return Ok(found);
    }
    scan(table, &asked, table.all_rows(), |page| {
        for (at, values) in page.columns() {
            let Some(numbers) = found.get_mut(at) else { continue };
            values
                .numbers()
                .unwrap_or_default()
                .iter()
                .filter(|value| !value.is_nan())
                .for_each(|value| numbers.add(*value));
        }
        ControlFlow::Continue(())
    })?;
    Ok(found)
}

/// How the cells of a column are given.
#[derive(Debug, Clone, Copy)]
enum Reads {
    Whole,
    Single,
    Double,
    /// A date, as its text in UTC: a recording's clock is another one.
    Date,
    /// A tick of a clock that sits there on the session's.
    Time(ClockPlace),
    /// A tick of a clock that no recording here places.
    Tick,
    Text,
}

/// The columns of a table as a format is given them.
struct Columns {
    told: Vec<ColumnOwned>,
    reads: Vec<Reads>,
    /// The places of those with whole numbers that may be rounded.
    rounded: Vec<usize>,
}

impl Columns {
    /// Those of `table`, whose `numbers` are known where its cells were looked at.
    fn of(captures: &Captures, table: &StoredRows, numbers: &HashMap<ColumnIndex, Numbers>) -> Self {
        let mut all = Self { told: Vec::new(), reads: Vec::new(), rounded: Vec::new() };
        for (at, column) in table.columns().places().iter().zip(table.columns().iter()) {
            let numbers = numbers.get(at).copied().unwrap_or(Numbers::NONE);
            let (reads, kind) = kind(captures, column, &numbers);
            if matches!(reads, Reads::Whole) && numbers.may_be_rounded() {
                all.rounded.push(all.reads.len());
            }
            all.reads.push(reads);
            all.told.push(ColumnOwned {
                name: column.name.clone(),
                unit: unit(column, reads),
                description: description(column, reads),
                role: Role::Value,
                kind,
            });
        }
        all
    }

    /// What was not read exactly.
    fn losses(&self) -> Vec<LossOwned> {
        let loss = |at: &usize| LossOwned {
            place: u16::try_from(*at).map_or(Place::Track(0), |part| Place::Part { track: 0, part }),
            kind: LossKind::Rounded,
            text: ROUNDED.to_owned(),
        };
        self.rounded.iter().map(loss).collect()
    }
}

/// How the cells of `column`, whose numbers are `numbers`, are given, and what a format is told of them.
fn kind(captures: &Captures, column: &Column, numbers: &Numbers) -> (Reads, Kind) {
    match &column.kind {
        ColumnKind::Number { stored } => match bounds(*stored) {
            Some((least, most)) if numbers.are_whole => {
                let (min, max) = (least.min(whole(numbers.least)), most.max(whole(numbers.most)));
                (Reads::Whole, Kind::Int { min, max })
            }
            None if *stored == Element::F32 && numbers.are_single => (Reads::Single, Kind::F32),
            _ => (Reads::Double, Kind::F64),
        },
        ColumnKind::Date => (Reads::Date, Kind::Text { chars_max: None }),
        ColumnKind::Time(clock) => match captures.placement().place(*clock) {
            Some(place) => (Reads::Time(place), Kind::Time),
            None => (Reads::Tick, Kind::Int { min: i64::MIN.into(), max: i64::MAX.into() }),
        },
        ColumnKind::Text | ColumnKind::Choice(_) => (Reads::Text, Kind::Text { chars_max: None }),
    }
}

/// The least and the greatest number that is stored as the whole numbers `stored`; `None` for any other.
fn bounds(stored: Element) -> Option<(i128, i128)> {
    Some(match stored {
        Element::I8 => (i8::MIN.into(), i8::MAX.into()),
        Element::I16 => (i16::MIN.into(), i16::MAX.into()),
        Element::I32 => (i32::MIN.into(), i32::MAX.into()),
        Element::I64 => (i64::MIN.into(), i64::MAX.into()),
        Element::U8 => (0, u8::MAX.into()),
        Element::U16 => (0, u16::MAX.into()),
        Element::U32 => (0, u32::MAX.into()),
        Element::U64 => (0, u64::MAX.into()),
        Element::F32 | Element::F64 | Element::ComplexI16 | Element::ComplexF32 | Element::Bool => return None,
    })
}

fn unit(column: &Column, reads: Reads) -> String {
    match reads {
        Reads::Tick => "ticks".to_owned(),
        Reads::Date => "UTC".to_owned(),
        _ => column.unit.symbol().to_owned(),
    }
}

/// What a file says that `column` holds.
fn description(column: &Column, reads: Reads) -> String {
    let role = match &column.role {
        ColumnRole::Independent => "Set by whoever measured".to_owned(),
        ColumnRole::Measured => String::new(),
        ColumnRole::ErrorOf(of) => format!("How far {of} may be off, plus and minus"),
        ColumnRole::Label => "Names the row".to_owned(),
    };
    let clock = match reads {
        Reads::Tick => "Ticks of a clock that no recording of the project places",
        Reads::Time(_) => "On the clock of the recordings",
        _ => "",
    };
    [role.as_str(), clock].into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(". ")
}

/// The rows of a table, read a part at a time.
struct TableRows {
    track: TrackOwned,
    table: Box<StoredRows>,
    places: Vec<ColumnIndex>,
    reads: Vec<Reads>,
    /// Whether one of them holds dates.
    has_dates: bool,
    rows: Rows,
    /// The part read last, and the place in it of the next row to give.
    part: Option<(Page, usize)>,
    /// How many rows to read at a time.
    part_rows: u64,
    /// The first row not read yet.
    next: u64,
    end: u64,
    losses: Vec<LossOwned>,
}

impl TableRows {
    /// Reads the next part; whether there is one.
    fn turn(&mut self) -> Result<bool, SourceError> {
        self.part = None;
        let page = loop {
            let end = self.next.saturating_add(self.part_rows).min(self.end);
            if self.next >= end {
                return Ok(false);
            }
            match self.table.rows(&self.places, RowIndex::new(self.next)..RowIndex::new(end)) {
                // long texts: fewer rows from here on, one at least
                Err(DatasetError::TooLong { .. }) if end - self.next > 1 => self.part_rows = (end - self.next) / 2,
                page => break page?,
            }
        };
        if page.is_empty() {
            return Ok(false);
        }
        self.next = self.next.saturating_add(page.len() as u64);
        self.part = Some((page, 0));
        Ok(true)
    }
}

impl Source for TableRows {
    fn track(&self) -> &TrackOwned {
        &self.track
    }

    fn next(&mut self) -> Result<Option<DataOwned>, SourceError> {
        while !self.rows.is_full() {
            let Some((page, at)) = self.part.as_mut().filter(|(page, at)| *at < page.len()) else {
                if self.turn()? {
                    continue;
                }
                break;
            };
            let dates = if self.has_dates { dates(page, *at) } else { Vec::new() };
            let cells = page.columns().iter().zip(&self.reads).enumerate();
            let date = |place: usize| dates.get(place).and_then(Option::as_deref);
            let row: Vec<Cell<'_>> = cells.map(|(place, ((_, values), reads))| cell(values.get(*at), *reads, date(place))).collect();
            self.rows.push(&row)?;
            *at += 1;
        }
        Ok(self.rows.take())
    }

    fn losses(&self) -> Vec<LossOwned> {
        self.losses.clone()
    }
}

/// The dates of the row at `at` of `page` as text, a place for each of its columns.
fn dates(page: &Page, at: usize) -> Vec<Option<String>> {
    let text = |cell: Option<TableCell<'_>>| match cell {
        Some(TableCell::Date(date)) => Wording::of_export().text(Cell::Time(date.raw())),
        _ => None,
    };
    page.columns().iter().map(|(_, values)| text(values.get(at))).collect()
}

/// `cell` of a column that `reads` so, as a format is given it; `date` is its text where it is one.
fn cell<'c>(cell: Option<TableCell<'c>>, reads: Reads, date: Option<&'c str>) -> Cell<'c> {
    match (cell, reads) {
        (Some(TableCell::Number(value)), Reads::Whole) => Cell::Int(whole(value)),
        (Some(TableCell::Number(value)), Reads::Single) => Cell::F32(single(value)),
        (Some(TableCell::Number(value)), _) => Cell::F64(value),
        (Some(TableCell::Time(tick)), Reads::Time(place)) => {
            place.checked_to_session(tick).map_or(Cell::NotRecorded, |at| Cell::Time(at.0))
        }
        (Some(TableCell::Time(Tick(at))), _) => Cell::Int(at.into()),
        (Some(TableCell::Text(text)), _) => Cell::Text(text),
        (Some(TableCell::Date(_)), _) => date.map_or(Cell::NotRecorded, Cell::Text),
        (Some(TableCell::Missing) | None, _) => Cell::NotRecorded,
    }
}
