//! The exact cells of single rows: the one under the pointer and those that are picked. What a long table is drawn of
//! may leave them out.

use super::read::{Scene, Tables};
use super::words;
use crate::reading::{Reader, Reading};
use eventfull_dataset::{Cell, Column, ColumnIndex, Columns, DatasetError, Page, Role, RowIndex, RowSet, Unit};
use eventfull_dataset_view::{Across, Place, PlotSpec};
use std::sync::Arc;

/// The most characters of the label of a row that are kept.
const LABEL_CHARS_MAX: usize = 64;

/// A number of a row, in the unit of its column.
#[derive(Debug, Clone, PartialEq)]
struct Value {
    column: String,
    unit: Unit,
    /// `None` where the cell is missing.
    number: Option<f64>,
    /// How far it may be off, plus and minus.
    error: Option<f64>,
}

impl Value {
    /// `gain 6.02 dB`, `gain 6.02 dB ± 0.1 dB`, `gain missing`.
    fn text(&self) -> String {
        let name = sw_panels::shown_name(&self.column);
        match (self.number, self.error) {
            (None, _) => format!("{name} missing"),
            (Some(number), None) => format!("{name} {}", words::amount(number, &self.unit)),
            (Some(number), Some(error)) => {
                format!("{name} {} ± {}", words::amount(number, &self.unit), words::amount(error.abs(), &self.unit))
            }
        }
    }
}

impl Value {
    /// Its name, its number and its unit, for a card.
    fn said(&self) -> (String, String, String) {
        let name = sw_panels::shown_name(&self.column);
        match (self.number, self.error) {
            (None, _) => (name, "missing".to_owned(), String::new()),
            (Some(number), None) => {
                let (number, unit) = words::parted(number, &self.unit);
                (name, number, unit)
            }
            (Some(number), Some(error)) => {
                let text = format!("{} ± {}", words::amount(number, &self.unit), words::amount(error.abs(), &self.unit));
                (name, text, String::new())
            }
        }
    }
}

/// One row of one table, as the plot shows it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Pin {
    /// Which table, 0 the plot's own.
    pub(super) table: usize,
    pub(super) row: RowIndex,
    /// The text of the first label column.
    label: Option<String>,
    /// What lies across; `None` for the rows themselves.
    across: Option<Value>,
    /// In the order of [PlotSpec::curves].
    curves: Vec<Value>,
}

impl Pin {
    /// Its values with their units: `B7, frequency 8000 Hz, gain 6.02 dB`.
    pub(super) fn text(&self) -> String {
        let label = self.label.iter().cloned();
        let values = self.across.iter().chain(&self.curves).map(Value::text);
        label.chain(values).collect::<Vec<_>>().join(", ")
    }

    /// What a card calls it: its label, or `Row 8`.
    pub(super) fn name(&self) -> String {
        let row = || format!("Row {}", self.row.get().saturating_add(1));
        self.label.clone().unwrap_or_else(row)
    }

    /// The name, number and unit of what lies across, then of its curves from `first` on and round to it.
    pub(super) fn said_from(&self, first: usize) -> Vec<(String, String, String)> {
        let (before, from) = self.curves.split_at(first.min(self.curves.len()));
        self.across.iter().chain(from).chain(before).map(Value::said).collect()
    }

    /// Where its points are in the plot of `scene`, each with its curve; none for a value without a place there.
    pub(super) fn places(&self, scene: &Scene) -> Vec<(usize, Place)> {
        let plot = &scene.plot;
        let across = match &self.across {
            None => Some(self.row.get() as f64),
            Some(value) => placed(value, &plot.bottom.unit),
        };
        let Some(x) = across.and_then(|value| plot.bottom.values.px(value)) else {
            return Vec::new();
        };
        let of = |(at, (value, curve)): (usize, (&Value, &eventfull_dataset_view::CurveSpec))| {
            let axis = plot.axis(curve.side)?;
            let up = axis.values.px(placed(value, &axis.unit)?)?;
            Some((at, Place { x, y: plot.size.height - up }))
        };
        self.curves.iter().zip(&scene.spec.curves).enumerate().filter_map(of).collect()
    }
}

/// `value` in `unit`.
fn placed(value: &Value, unit: &Unit) -> Option<f64> {
    Some(value.number? * value.unit.factor_to(unit)?)
}

/// Which rows are asked for: those of a table each, and the columns by `spec`.
#[derive(Clone)]
struct Key {
    tables: Arc<Tables>,
    across: Across,
    curves: Vec<String>,
    rows: Vec<(usize, RowSet)>,
}

impl Key {
    fn new(scene: &Scene, rows: Vec<(usize, RowSet)>) -> Self {
        let curves = scene.spec.curves.iter().map(|curve| curve.column.clone()).collect();
        Self {
            tables: Arc::clone(&scene.tables),
            across: scene.spec.across.clone(),
            curves,
            rows,
        }
    }

    fn is_of(&self, scene: &Scene) -> bool {
        let curves = scene.spec.curves.iter().map(|curve| &curve.column);
        Arc::ptr_eq(&self.tables, &scene.tables) && self.across == scene.spec.across && self.curves.iter().eq(curves)
    }
}

/// The cells of the rows last asked for.
pub(super) struct Pins {
    reading: Reading<(Key, Vec<Pin>)>,
    asked: Option<Key>,
    held: Option<(Key, Vec<Pin>)>,
}

impl Pins {
    pub(super) fn new(reader: Reader) -> Self {
        Self { reading: Reading::new(reader), asked: None, held: None }
    }

    /// The rows `rows` of the tables of `scene`, as far as they are read, and no others; those that are not are asked
    /// for. A row that can't be read is left out: the plot says why its own read failed.
    pub(super) fn of(&mut self, scene: &Scene, rows: Vec<(usize, RowSet)>) -> &[Pin] {
        let answer = self.reading.poll();
        let is_answered = answer.is_some();
        if let Some(answer) = answer {
            self.held = answer.ok();
        }
        let is_asked = self.asked.as_ref().is_some_and(|key| key.is_of(scene) && key.rows == rows);
        if !is_asked {
            self.ask(scene, Key::new(scene, rows));
        }
        if is_answered || !is_asked {
            self.let_go();
        }
        let held = self.held.as_ref().filter(|(key, _)| key.is_of(scene));
        held.map(|(_, pins)| pins.as_slice()).unwrap_or_default()
    }

    fn ask(&mut self, scene: &Scene, key: Key) {
        self.asked = Some(key.clone());
        if key.rows.is_empty() {
            return;
        }
        let spec = scene.spec.clone();
        self.reading.ask(move || {
            let mut pins = Vec::new();
            for (table, rows) in &key.rows {
                read(&key.tables, &spec, *table, rows, &mut pins).map_err(|why| why.to_string())?;
            }
            Ok((key, pins))
        });
    }

    /// Drops the rows that are not asked for any more: they may have been let go while they were read.
    fn let_go(&mut self) {
        if let Some(((_, pins), asked)) = self.held.as_mut().zip(self.asked.as_ref()) {
            pins.retain(|pin| asked.rows.iter().any(|(table, rows)| *table == pin.table && rows.contains(pin.row)));
        }
    }
}

/// A column to read, and the one that says how far it may be off.
struct Source<'a> {
    at: ColumnIndex,
    column: &'a Column,
    /// With the factor into the unit of the column.
    error: Option<(ColumnIndex, f64)>,
}

impl Source<'_> {
    fn value(&self, page: &Page, place: usize) -> Value {
        let number = |at: ColumnIndex| page.cell(at, place).and_then(Cell::number);
        Value {
            column: self.column.name.clone(),
            unit: self.column.unit.clone(),
            number: number(self.at),
            error: self.error.and_then(|(at, by)| Some(number(at)? * by)),
        }
    }
}

/// The columns a plot shows of a row.
struct Sources<'a> {
    label: Option<ColumnIndex>,
    across: Option<Source<'a>>,
    curves: Vec<Source<'a>>,
}

impl<'a> Sources<'a> {
    fn new(columns: &'a Columns, spec: &PlotSpec) -> Result<Self, DatasetError> {
        let source = |name: &str| {
            let at = columns.find_number(name)?;
            let column = columns.get(at)?;
            let error = columns.error_of(name);
            let error = error.and_then(|at| Some((at, columns.get(at).ok()?.unit.factor_to(&column.unit)?)));
            Ok::<_, DatasetError>(Source { at, column, error })
        };
        let across = match &spec.across {
            Across::Rows => None,
            Across::Column(name) => Some(source(name)?),
        };
        let mut labels = columns.places().into_iter().zip(columns.iter()).filter(|(_, column)| column.role == Role::Label);
        Ok(Self {
            label: labels.next().map(|(at, _)| at),
            across,
            curves: spec.curves.iter().map(|curve| source(&curve.column)).collect::<Result<_, _>>()?,
        })
    }

    /// The columns to read, each once.
    fn places(&self) -> Vec<ColumnIndex> {
        let numbers = self.across.iter().chain(&self.curves);
        let numbers = numbers.flat_map(|source| [Some(source.at), source.error.map(|(at, _)| at)]);
        let mut places: Vec<ColumnIndex> = numbers.flatten().chain(self.label).collect();
        places.sort_unstable();
        places.dedup();
        places
    }

    /// The row of the table `table` that is at `place` in `page`.
    fn pin(&self, table: usize, page: &Page, (place, row): (usize, RowIndex)) -> Pin {
        let label = self.label.and_then(|at| match page.cell(at, place)? {
            Cell::Text(text) => Some(sw_panels::shown(&text.chars().take(LABEL_CHARS_MAX).collect::<String>())),
            _ => None,
        });
        Pin {
            table,
            row,
            label,
            across: self.across.as_ref().map(|source| source.value(page, place)),
            curves: self.curves.iter().map(|source| source.value(page, place)).collect(),
        }
    }
}

/// Adds the cells of `rows` of the table `at` to `pins`.
fn read(tables: &Tables, spec: &PlotSpec, at: usize, rows: &RowSet, pins: &mut Vec<Pin>) -> Result<(), DatasetError> {
    let Some(table) = tables.get(at) else {
        return Ok(());
    };
    let sources = Sources::new(table.source.columns(), spec)?;
    let page = table.source.picked(&sources.places(), rows)?;
    pins.extend(page.rows().iter().enumerate().map(|(place, row)| sources.pin(at, &page, (place, *row))));
    Ok(())
}
