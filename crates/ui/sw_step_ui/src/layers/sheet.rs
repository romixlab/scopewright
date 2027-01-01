//! The table of the layers while it is made: columns of numbers over one column across.

use super::{Axes, Kind, Layer, Layers, Line, numbers};
use crate::tables::{TableId, Tables};
use core::ops::Range;
use eventfull_dataset::{
    Column, ColumnIndex, Columns, Conditions, DatasetError, HeldTable, NAME_BYTES_MAX, Role, RowIndex, TableSource, Unit, Values,
};
use eventfull_dataset_view::Across;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataRefOwned};
use sw_plot_ui::OpenTable;
use ww_api::prelude::MaxLen;

/// The room kept in a name for what tells it from another of the same name.
const NAME_ROOM: usize = 8;

/// What a column is, and the column that went in which it is about.
pub(super) type About = (Kind, Option<(TableId, ColumnIndex)>);

/// A column of the sheet.
struct Held {
    kind: Kind,
    /// The column that went in which it is about.
    of: Option<(TableId, ColumnIndex)>,
    /// The table it came from, 0 the first that went in, and its name there: an error column names another by them.
    origin: (usize, String),
    column: Column,
    /// From the first row on; the rows after its end are missing.
    cells: Vec<f64>,
    /// Whether its rows are those of a table that went in.
    is_beside: bool,
}

impl Held {
    fn is_error(&self) -> bool {
        matches!(self.column.role, Role::ErrorOf(_))
    }
}

/// A table that went in.
struct WentIn {
    table: TableId,
    /// Where its rows lie.
    rows: Range<usize>,
    /// What the names of its columns end with: its own name, for all but the first.
    suffix: String,
}

/// The columns so far.
pub(super) struct Sheet {
    across: Option<(Column, Vec<f64>)>,
    /// The rows of the first table that went in, which come first.
    input_rows: usize,
    /// The tables that went in.
    inputs: Vec<WentIn>,
    rows: usize,
    held: Vec<Held>,
    names: BTreeSet<String>,
    /// The table whose columns are laid now.
    table: usize,
    /// What the names of the columns laid now end with, that of their table.
    suffix: String,
    conditions: Conditions,
}

/// Whether numbers in `a` stand on the axis of those in `b` as they are.
fn is_one_unit(a: &Unit, b: &Unit) -> bool {
    a.factor_to(b).is_some_and(|factor| (factor - 1.0).abs() < f64::EPSILON)
}

/// The greatest size among `cells`; 0 where all are missing.
fn greatest(cells: impl Iterator<Item = f64>) -> f64 {
    cells.map(f64::abs).filter(|size| size.is_finite()).fold(0.0, f64::max)
}

/// `cells` less those of each of `parts`; missing where one of them is.
fn less<'a>(cells: &[f64], parts: impl Iterator<Item = &'a Held>) -> Vec<f64> {
    let mut rest = cells.to_vec();
    for part in parts {
        let cells = part.cells.iter().copied().chain(core::iter::repeat(f64::NAN));
        rest.iter_mut().zip(cells).for_each(|(rest, part)| *rest -= part);
    }
    rest
}

/// `cells` from the row `from` on, missing before it.
fn shifted(from: usize, cells: &[f64]) -> Vec<f64> {
    let mut all = vec![f64::NAN; from];
    all.extend_from_slice(cells);
    all
}

/// Whether `a` and `b` have cells in the same rows and are nowhere further apart than `least`.
fn is_same(a: &[f64], b: &[f64], least: f64) -> bool {
    let apart = || a.iter().zip(b).map(|(a, b)| a - b);
    apart().any(f64::is_finite) && greatest(apart()) <= least
}

impl Sheet {
    /// The columns of `axes` as they went in, with their errors.
    pub(super) fn new(tables: &Tables, axes: &Axes) -> Result<Self, DatasetError> {
        let first = tables.get(axes.main.table).expect("the axes are of tables of the view");
        let mut sheet = Self::of(&*first.source, &axes.main)?;
        for line in &axes.further {
            let table = tables.get(line.table).expect("the axes are of tables of the view");
            sheet.further(table, line)?;
        }
        Ok(sheet)
    }

    /// The columns of the first table alone.
    fn of(source: &dyn TableSource, line: &Line) -> Result<Self, DatasetError> {
        let columns = source.columns();
        // counted once: a table that grows has more rows at the next column
        let rows = source.all_rows();
        let across = match line.across {
            Some(at) => Some((columns.get(at)?.clone(), numbers(source, at, rows.clone())?)),
            None => None,
        };
        let mut sheet = Self {
            names: across.iter().map(|(column, _)| column.name.clone()).collect(),
            input_rows: across.as_ref().map_or(0, |(_, cells)| cells.len()),
            rows: 0,
            inputs: Vec::new(),
            across,
            held: Vec::new(),
            table: 0,
            suffix: String::new(),
            conditions: source.conditions().clone(),
        };
        sheet.went_in(source, line, (0, rows))?;
        let longest = sheet.held.iter().map(|held| held.cells.len()).max().unwrap_or(0);
        sheet.input_rows = sheet.input_rows.max(longest);
        sheet.rows = sheet.input_rows;
        sheet.inputs.push(WentIn {
            table: line.table,
            rows: 0..sheet.input_rows,
            suffix: String::new(),
        });
        Ok(sheet)
    }

    /// Adds the rows of `table` along the axis of the first one, with its columns of `line` as they went in.
    fn further(&mut self, table: &OpenTable, line: &Line) -> Result<(), DatasetError> {
        let source = &*table.source;
        let Some(at) = line.across else { return Ok(()) };
        let rows = source.all_rows();
        let places = numbers(source, at, rows.clone())?;
        let Some(from) = self.append(&source.columns().get(at)?.unit, &places) else {
            return Ok(());
        };
        self.next_table();
        self.suffix = format!(", {}", table.name());
        self.went_in(source, line, (from, rows))?;
        let suffix = core::mem::take(&mut self.suffix);
        self.inputs.push(WentIn { table: line.table, rows: from..self.rows, suffix });
        Ok(())
    }

    /// Lays the columns of `line` in `rows` of `source`, with their errors, from the row `from` on.
    fn went_in(&mut self, source: &dyn TableSource, line: &Line, (from, rows): (usize, Range<RowIndex>)) -> Result<(), DatasetError> {
        let columns = source.columns();
        let cells = |at: ColumnIndex| -> Result<Vec<f64>, DatasetError> { Ok(shifted(from, &numbers(source, at, rows.clone())?)) };
        for at in &line.values {
            let column = columns.get(*at)?;
            self.put((Kind::Input, Some((line.table, *at))), column, cells(*at)?, true);
            if let Some(at) = columns.error_of(&column.name) {
                self.put((Kind::Input, None), columns.get(at)?, cells(at)?, true);
            }
        }
        Ok(())
    }

    /// The next columns are those of another table.
    pub(super) fn next_table(&mut self) {
        self.table += 1;
    }

    /// The column across, and the places of all rows.
    pub(super) fn across(&self) -> Option<(&Column, &[f64])> {
        self.across.as_ref().map(|(column, cells)| (column, cells.as_slice()))
    }

    /// The column that went in as `at`, and its cells; a further table's are missing in the rows of those before it.
    pub(super) fn input(&self, at: (TableId, ColumnIndex)) -> Option<(&Column, &[f64])> {
        let held = self.held.iter().find(|held| held.kind == Kind::Input && held.of == Some(at))?;
        Some((&held.column, &held.cells))
    }

    fn put(&mut self, (kind, of): About, column: &Column, cells: Vec<f64>, is_beside: bool) {
        let named = format!("{}{}{}", kind.prefix(), column.name, self.suffix);
        let name = self.free_name(&named);
        self.names.insert(name.clone());
        let role = if matches!(column.role, Role::ErrorOf(_)) {
            column.role.clone()
        } else {
            Role::Measured
        };
        self.held.push(Held {
            kind,
            of,
            origin: (self.table, column.name.clone()),
            column: Column::number(&name, column.unit.symbol()).role(role),
            cells,
            is_beside,
        });
    }

    /// `name`, cut to what a column may have, with a number where another column has it.
    fn free_name(&self, name: &str) -> String {
        if !self.names.contains(name) && name.len() <= NAME_BYTES_MAX {
            return name.to_owned();
        }
        let cut = name.get(..name.floor_char_boundary(NAME_BYTES_MAX - NAME_ROOM)).unwrap_or(name);
        let mut numbered = (2u32..).map(|other| format!("{cut} {other}"));
        // as many names are taken as there are columns, so one of the numbers is free
        numbered.find(|name| !self.names.contains(name)).unwrap_or_default()
    }

    /// Lays `columns` beside the rows of `table`, which went in: each with its cells, and what it is of which column. Whether
    /// the table is in the plot.
    pub(super) fn beside<'a>(&mut self, table: TableId, columns: impl Iterator<Item = (About, &'a Column, &'a [f64])>) -> bool {
        let Some(own) = self.inputs.iter().find(|own| own.table == table) else {
            return false;
        };
        let rows = own.rows.clone();
        self.suffix.clone_from(&own.suffix);
        for (about, column, cells) in columns {
            let cells = shifted(rows.start, cells.get(..rows.len()).unwrap_or(cells));
            self.put(about, column, cells, true);
        }
        self.suffix.clear();
        true
    }

    /// Adds rows at `places`, which are in `unit`. The first of them, or `None` where they do not go along the axis.
    pub(super) fn append(&mut self, unit: &Unit, places: &[f64]) -> Option<usize> {
        let (column, cells) = self.across.as_mut()?;
        let factor = unit.factor_to(&column.unit)?;
        let from = self.rows;
        cells.extend(places.iter().map(|place| place * factor));
        self.rows += places.len();
        Some(from)
    }

    /// Lays `cells` along the rows added from the row `from` on.
    pub(super) fn after(&mut self, kind: Kind, column: &Column, from: usize, cells: &[f64]) {
        self.joined(kind, column, Vec::new(), (from, cells));
    }

    /// Lays `first` beside the rows from the first on and `added` along the rows from its place on.
    pub(super) fn joined(&mut self, kind: Kind, column: &Column, first: Vec<f64>, (from, added): (usize, &[f64])) {
        let mut all = first;
        all.resize(from, f64::NAN);
        all.extend_from_slice(added);
        self.put((kind, None), column, all, false);
    }

    /// Adds what each input has left after what was taken away and what took its place; else what lies over it. Not where it
    /// is less than `least` of the input, nor where the step gives the same itself.
    pub(super) fn rests(&mut self, least: f64) {
        self.next_table();
        let inputs: Vec<_> = self
            .held
            .iter()
            .filter(|held| held.kind == Kind::Input && !held.is_error())
            .map(|held| held.of)
            .collect();
        for of in inputs {
            if let Some((column, cells)) = self.rest(of, least) {
                self.put((Kind::Rest, of), &column, cells, true);
            }
        }
    }

    /// The columns of `kind` beside the input that are about its column `of`, without those of errors.
    fn about(&self, of: Option<(TableId, ColumnIndex)>, kind: Kind) -> impl Iterator<Item = &Held> {
        let beside = self.held.iter().filter(|held| held.is_beside && !held.is_error());
        beside.filter(move |held| held.of == of && held.kind == kind)
    }

    /// What the input `of` has left, see [Self::rests].
    fn rest(&self, of: Option<(TableId, ColumnIndex)>, least: f64) -> Option<(Column, Vec<f64>)> {
        let about = |kind: Kind| self.about(of, kind);
        let input = about(Kind::Input).next()?;
        let base = about(Kind::Result).next().or_else(|| about(Kind::Over).next())?;
        let has_unit = |held: &&Held| is_one_unit(&held.column.unit, &input.column.unit);
        if !has_unit(&base) {
            return None;
        }
        let rest = less(&input.cells, core::iter::once(base).chain(about(Kind::Taken).filter(has_unit)));
        let least = least * greatest(input.cells.iter().copied());
        let mut own = self.held.iter().filter(|held| held.kind == Kind::Own && held.is_beside && has_unit(held));
        if greatest(rest.iter().copied()) <= least || own.any(|own| is_same(&own.cells, &rest, least)) {
            return None;
        }
        Some((input.column.clone(), rest))
    }

    /// The table of all columns, and what each is.
    pub(super) fn layers(mut self, table: &OpenTable, apart: Vec<String>) -> Result<Layers, DatasetError> {
        self.name_errors();
        let all = self.held.iter().filter(|held| !held.is_error());
        let all = all.map(|held| Layer { kind: held.kind, column: held.column.name.clone() }).collect();
        let across = self.across.as_ref().map_or(Across::Rows, |(column, _)| Across::Column(column.name.clone()));
        let is_longer = self.rows > self.input_rows;
        let mut columns = Vec::new();
        let mut cells = Vec::new();
        for (column, mut numbers) in self.across.into_iter().chain(self.held.into_iter().map(|held| (held.column, held.cells))) {
            numbers.resize(self.rows, f64::NAN);
            columns.push(Column::number(&column.name, column.unit.symbol()).role(column.role));
            cells.push(Values::Numbers(numbers));
        }
        let held = HeldTable::new(Columns::new(columns)?, self.conditions, cells)?;
        let limits = if table.limits.check(held.columns()).is_ok() {
            Arc::clone(&table.limits)
        } else {
            Arc::default()
        };
        // rows that are none of the table's own must not be picked in it
        let at = if is_longer { beside(&table.at) } else { table.at.clone() };
        let table = OpenTable { at, source: Arc::new(held), limits };
        Ok(Layers { table, across, all, apart, off: Vec::new() })
    }

    /// Makes each error column name the column it is of as that is called here. One of a column that is not here goes.
    fn name_errors(&mut self) {
        let named: Vec<_> = self
            .held
            .iter()
            .filter(|held| !held.is_error())
            .map(|held| (held.origin.clone(), held.column.clone()))
            .collect();
        self.held.retain_mut(|held| {
            let Role::ErrorOf(of) = &held.column.role else {
                return true;
            };
            let origin = (held.origin.0, of.clone());
            let found = named.iter().find(|(other, _)| *other == origin);
            let found = found.filter(|(_, column)| held.column.unit.factor_to(&column.unit).is_some());
            let Some((_, column)) = found else {
                return false;
            };
            held.column.role = Role::ErrorOf(column.name.clone());
            true
        });
    }
}

/// A place beside that of the table at `at`, for rows it does not have.
fn beside(at: &DataRefOwned) -> DataRefOwned {
    let path: &str = &at.path.0;
    MaxLen::new(format!("{path} with the step"))
        .map_or_else(|_| at.clone(), |path| DataRefOwned { path: DataPathOwned(path), ..at.clone() })
}
