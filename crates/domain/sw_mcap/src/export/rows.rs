//! Rows of a table that have a time, a message each.

use super::name::{identifier, unique};
use super::schema::{self, FieldDef, Holds, LOG_LEVEL, LOG_LEVELS, LOG_MESSAGE, LOG_NAME, LOG_TIME};
use super::time::LogTimes;
use super::{ChannelDef, File};
use crate::wire::{Value, put, put_message};
use eventfull_export_module::api::{CellsOwned, ColumnOwned, Kind, LossKind, LossOwned, Place, Role};
use eventfull_export_module::{Cell, Result, losses, unfit};
use std::collections::{BTreeMap, BTreeSet};

/// The largest whole number that a viewer, which counts in doubles, reads exactly.
const WHOLE_MAX: i128 = 1 << 53;
/// Digits a double always keeps.
const DIGITS_KEPT_MAX: u8 = 15;

/// A column as a field.
#[derive(Debug)]
struct Field {
    /// The place of the column.
    column: usize,
    name: String,
    number: u32,
    holds: Holds,
    kind: Kind,
    /// Whether it is the end of the row, told as how long the row lasts.
    is_end: bool,
}

/// The columns that make a log line.
#[derive(Debug, Clone, Copy)]
struct Line {
    level: usize,
    message: usize,
    /// Where it was logged.
    name: Option<usize>,
}

/// Rows being written.
#[derive(Debug)]
pub(super) struct Rows {
    columns: Vec<ColumnOwned>,
    /// The column with the time.
    start: usize,
    fields: Vec<Field>,
    line: Option<Line>,
    times: LogTimes,
    channel: u16,
    /// Values that were not recorded and are absent.
    absent: u64,
    /// Rows without a time.
    timeless: u64,
}

/// What the values of `kind` are written as.
fn holds(kind: Kind) -> Holds {
    match kind {
        Kind::Bool => Holds::Bool,
        Kind::Int { min, max } if min >= 0 && max <= i128::from(u64::MAX) => Holds::Uint64,
        Kind::Int { min, max } if min >= i128::from(i64::MIN) && max <= i128::from(i64::MAX) => Holds::Int64,
        // a time that is not the row's own: nanoseconds on the clock of the file
        Kind::Time => Holds::Int64,
        Kind::F32 => Holds::Float,
        Kind::Decimal { .. } | Kind::Ratio { .. } | Kind::F64 => Holds::Double,
        Kind::Bytes { .. } => Holds::Bytes,
        Kind::Int { .. } | Kind::Text { .. } | Kind::Unknown(_) => Holds::Text,
    }
}

/// The columns of `columns` that make a log line: a text that is the level, and the message.
fn line(columns: &[ColumnOwned]) -> Option<Line> {
    let find = |names: &[&str]| {
        let is_text = |column: &ColumnOwned| matches!(column.kind, Kind::Text { .. });
        columns
            .iter()
            .position(|column| is_text(column) && names.iter().any(|name| column.name.eq_ignore_ascii_case(name)))
    };
    Some(Line {
        level: find(&["severity", "level"])?,
        message: find(&["message"])?,
        name: find(&["target", "name", "module"]),
    })
}

/// The level of `foxglove.Log` that `text` names.
fn level(text: &str) -> u64 {
    let text = text.to_ascii_uppercase();
    let name = match text.as_str() {
        "TRACE" | "VERBOSE" => "DEBUG",
        "NOTICE" => "INFO",
        "WARN" => "WARNING",
        "ERR" => "ERROR",
        "CRITICAL" | "PANIC" => "FATAL",
        other => other,
    };
    let known = LOG_LEVELS.iter().find(|(level, _)| *level == name);
    known.map_or(0, |(_, number)| *number as u64)
}

impl Rows {
    pub(super) fn of(columns: &[ColumnOwned], times: LogTimes) -> Result<Self> {
        let is_time = |column: &ColumnOwned, role| column.role == role && column.kind == Kind::Time;
        let start = columns.iter().position(|column| is_time(column, Role::Start));
        let start = start.ok_or_else(|| {
            let why = "MCAP holds messages with a time, and these rows have none. CSV, Excel and JSON hold them.";
            unfit(Place::Track(0), why)
        })?;
        let mut taken = BTreeSet::new();
        let fields = (1..).zip(columns.iter().enumerate().filter(|(place, _)| *place != start));
        let fields = fields.map(|(number, (column, def))| {
            let is_end = is_time(def, Role::End);
            let name = if is_end { "duration".to_owned() } else { identifier(&def.name) };
            Field {
                column,
                name: unique(name, &mut taken),
                number,
                holds: if is_end { Holds::Double } else { holds(def.kind) },
                kind: def.kind,
                is_end,
            }
        });
        Ok(Self {
            fields: fields.collect(),
            line: line(columns),
            columns: columns.to_vec(),
            start,
            times,
            channel: 0,
            absent: 0,
            timeless: 0,
        })
    }

    pub(super) fn losses(&self) -> Vec<LossOwned> {
        let place = |column: usize| Place::Part { track: 0, part: column as u16 };
        if let Some(line) = self.line {
            // the line of the item says again what the message says
            let is_told = |column: usize| [Some(line.level), Some(line.message), line.name].contains(&Some(column));
            let left = self.fields.iter().filter(|field| !is_told(field.column));
            let left = left.filter(|field| !self.columns.get(field.column).is_some_and(|column| column.name.eq_ignore_ascii_case("text")));
            return left.map(|field| losses::not_held(place(field.column), "this column in a log line")).collect();
        }
        self.fields
            .iter()
            .filter_map(|field| lost(field.kind, place(field.column)).filter(|_| !field.is_end))
            .collect()
    }

    pub(super) fn begin(&mut self, file: &mut File) -> Result<()> {
        let topic = file.topic.clone();
        let (def, metadata) = if self.line.is_some() {
            (schema::log(), BTreeMap::new())
        } else {
            let fields: Vec<_> = self.fields.iter().map(|field| FieldDef::plain(&field.name, field.number, field.holds)).collect();
            (schema::own(&identifier(&topic), &fields, None), self.metadata())
        };
        let schema = file.schema(&def)?;
        self.channel = file.channel(ChannelDef { topic: &topic, schema, metadata })?;
        Ok(())
    }

    /// The unit, the name and the sentence of each field that has one.
    fn metadata(&self) -> BTreeMap<String, String> {
        let mut told = BTreeMap::new();
        for field in &self.fields {
            let Some(column) = self.columns.get(field.column) else { continue };
            let unit = match column.kind {
                _ if field.is_end => "s",
                Kind::Time => "ns",
                _ => column.unit.as_str(),
            };
            let name = if column.name == field.name { "" } else { &column.name };
            for (what, text) in [("unit", unit), ("name", name), ("description", &column.description)] {
                if !text.is_empty() {
                    told.insert(format!("{what}.{}", field.name), text.to_owned());
                }
            }
        }
        told
    }

    pub(super) fn block(&mut self, columns: &[CellsOwned], file: &mut File) -> Result<()> {
        let rows = columns.first().map_or(0, |cells| cells.values.len());
        for row in 0..rows {
            let Cell::Time(tick) = self.cell(columns, self.start, row) else {
                self.timeless += 1;
                continue;
            };
            let data = match self.line {
                Some(line) => self.line(line, (columns, row), tick),
                None => self.row((columns, row), tick),
            };
            let at = self.times.at(tick);
            file.message(self.channel, at, &data)?;
        }
        Ok(())
    }

    /// The cell of the column at `column` in `row`.
    // spirit-level: allow(exact-units-plain-number) the places of a table of the export's contract
    fn cell<'c>(&self, columns: &'c [CellsOwned], column: usize, row: usize) -> Cell<'c> {
        match (self.columns.get(column), columns.get(column)) {
            (Some(def), Some(cells)) => Cell::of(def.kind, cells, row),
            _ => Cell::NotRecorded,
        }
    }

    /// The message of a row that starts at `tick`.
    fn row(&mut self, (columns, row): (&[CellsOwned], usize), tick: i64) -> Vec<u8> {
        let mut out = Vec::new();
        let mut absent = 0;
        for field in &self.fields {
            let cell = self.cell(columns, field.column, row);
            let cell = match cell {
                Cell::Time(end) if field.is_end => self.times.between(tick, end).map_or(Cell::NotRecorded, |lasts| Cell::F64(lasts.get())),
                Cell::Time(at) => self.times.signed(at).map_or(Cell::NotRecorded, |at| Cell::Int(at.into())),
                cell => cell,
            };
            absent += u64::from(!value(&mut out, field, cell));
        }
        self.absent += absent;
        out
    }

    /// The log line of a row at `tick`.
    fn line(&mut self, line: Line, (columns, row): (&[CellsOwned], usize), tick: i64) -> Vec<u8> {
        let at = self.times.signed(tick).unwrap_or(0);
        let text = |column: usize| match self.cell(columns, column, row) {
            Cell::Text(text) => text,
            _ => "",
        };
        let mut out = Vec::new();
        put_message(&mut out, LOG_TIME, |out| {
            put(out, 1, Value::Varint(at.div_euclid(1_000_000_000) as u64));
            put(out, 2, Value::Varint(at.rem_euclid(1_000_000_000) as u64));
        });
        put(&mut out, LOG_LEVEL, Value::Varint(level(text(line.level))));
        put(&mut out, LOG_MESSAGE, Value::Bytes(text(line.message).as_bytes()));
        if let Some(name) = line.name {
            put(&mut out, LOG_NAME, Value::Bytes(text(name).as_bytes()));
        }
        out
    }

    /// What only the rows showed.
    pub(super) fn end(&self) -> Vec<LossOwned> {
        let told = |count: u64, text: &str| {
            (count > 0).then(|| LossOwned {
                place: Place::Track(0),
                kind: LossKind::NotHeld,
                text: format!("{text}: {count}."),
            })
        };
        let mut losses = self.times.end();
        losses.extend(told(self.absent, "Values that were not recorded are absent from their messages"));
        losses.extend(told(self.timeless, "Rows without a time are left out"));
        losses
    }
}

/// What the values of `kind` lose at `place`.
fn lost(kind: Kind, place: Place) -> Option<LossOwned> {
    match kind {
        Kind::Int { .. } if holds(kind) == Holds::Text => {
            let text = "Whole numbers beyond 64 bits are written as text.".to_owned();
            Some(LossOwned { place, kind: LossKind::AsText, text })
        }
        Kind::Int { min, max } if min < -WHOLE_MAX || max > WHOLE_MAX => Some(losses::read_rounded(place)),
        Kind::Decimal { digits_max } if digits_max > DIGITS_KEPT_MAX => {
            let text = format!("Numbers of more than {DIGITS_KEPT_MAX} digits are rounded to a double-precision number.");
            Some(LossOwned { place, kind: LossKind::Rounded, text })
        }
        Kind::Ratio { .. } => Some(losses::ratio_to_double(place)),
        _ => None,
    }
}

/// `cell` as a double.
fn double(cell: Cell<'_>) -> f64 {
    match cell {
        Cell::F64(value) => value,
        Cell::F32(value) => value.into(),
        Cell::Int(value) => value as f64,
        // the parser rounds once, where a product with a power of ten would round twice
        Cell::Decimal { mantissa, exponent } => format!("{mantissa}e{exponent}").parse().unwrap_or(f64::NAN),
        Cell::Ratio { num, den } => num as f64 / den as f64,
        _ => f64::NAN,
    }
}

/// `cell` as a number of single precision, as the column holds it.
fn single(cell: Cell<'_>) -> f32 {
    match cell {
        Cell::F32(value) => value,
        _ => f32::NAN,
    }
}

/// Adds `cell` as `field`; whether it has a place there. A number that was not recorded is NaN.
fn value(out: &mut Vec<u8>, field: &Field, cell: Cell<'_>) -> bool {
    let value = match (field.holds, cell) {
        // nothing is there, which an absent field says
        (_, Cell::Empty) => return true,
        (Holds::Double, cell) => Value::Fixed64(double(cell).to_bits()),
        (Holds::Float, cell) => Value::Fixed32(single(cell).to_bits()),
        (Holds::Bool, Cell::Bool(value)) => Value::Varint(value.into()),
        // the bits of a number below 0 are those of its 64
        (Holds::Int64 | Holds::Uint64, Cell::Int(value)) => Value::Varint(value as u64),
        (Holds::Text, Cell::Text(text)) => Value::Bytes(text.as_bytes()),
        (Holds::Text, Cell::Int(value)) => {
            put(out, field.number, Value::Bytes(value.to_string().as_bytes()));
            return true;
        }
        (Holds::Bytes, Cell::Bytes(bytes)) => Value::Bytes(bytes),
        _ => return false,
    };
    put(out, field.number, value);
    true
}
