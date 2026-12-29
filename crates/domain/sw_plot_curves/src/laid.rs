//! The tables of a plot as they are read: each with every curve, its own ones lifted, the others empty.

use crate::axes::Axes;
use crate::curves::{Added, Curves, Lift, Which};
use crate::view::{Cells, View};
use eventfull_dataset::{Column, ColumnIndex, Columns, DatasetError, Role, TableSource, Unit};
use eventfull_dataset_view::{CurveSpec, PlotSpec, Side};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The most bytes of the name that a curve of another table is read by; a column's name holds 255.
const KEY_BYTES_MAX: usize = 200;

/// Another table, as whoever opens it answers.
#[derive(Clone)]
pub enum Found {
    /// It is not open yet.
    Opening,
    /// The project has none at the path.
    Gone,
    /// It can't be read, and why.
    Failed(String),
    /// The table.
    Open(Arc<dyn TableSource>),
}

/// What became of a curve of another table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// It is drawn.
    Drawn,
    /// A person hid it.
    Hidden,
    /// Its table is not open yet.
    Opening,
    /// Its table is not in the project any more.
    Gone,
    /// It can't be drawn, as a sentence that says why.
    Off(String),
}

impl Standing {
    /// What the legend adds to the name of the curve, and the sentence that says why it is not drawn.
    pub fn said(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Drawn => ("", None),
            Self::Hidden => (", hidden", Some("It is hidden. Its menu shows it again.")),
            Self::Opening => (", opening", Some("Its table is being opened.")),
            Self::Gone => (", gone", Some("Its table is gone from the project. A table at the same path brings it back.")),
            Self::Off(why) => (", not drawn", Some(why)),
        }
    }
}

/// A table of a plot.
#[derive(Clone)]
pub struct LaidTable {
    /// Its path; `None` for the plot's own.
    pub path: Option<String>,
    /// What the plot reads: a column for each of its curves, under [LaidCurve::key].
    pub view: Arc<dyn TableSource>,
    /// The table itself, with the true cells.
    pub plain: Arc<dyn TableSource>,
    /// Its column that lies across; `None` for the rows.
    pub across: Option<String>,
}

/// A curve of a plot, drawn from one of its tables.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidCurve {
    /// Which of [Laid::tables].
    pub table: usize,
    /// Its place in [Curves::added]; `None` for one of the plot's own table.
    pub added: Option<usize>,
    /// The column of its table.
    pub column: String,
    /// The unit of the column.
    pub unit: Unit,
    /// The name it is read by, unlike that of every other.
    pub key: String,
    /// The axis it stands on.
    pub side: Side,
    /// How it is drawn away from its values.
    pub lift: Lift,
}

impl LaidCurve {
    /// Which curve it is, for a change of it.
    pub fn which(&self) -> Which {
        self.added.map_or_else(|| Which::Own(self.column.clone()), Which::Added)
    }
}

/// The tables and the curves of a plot. The own table is the first, its curves come before the others.
#[derive(Clone)]
pub struct Laid {
    /// The tables; one for each curve of another table.
    pub tables: Vec<LaidTable>,
    /// The curves, as the plot has them.
    pub curves: Vec<LaidCurve>,
}

impl Laid {
    /// Whether it is the own table alone, each curve at its values: a plot can read the table itself.
    pub fn is_plain(&self) -> bool {
        self.tables.len() == 1 && self.curves.iter().all(|curve| curve.lift.is_none())
    }

    /// Whether the column `column` of the own table is drawn away from its values.
    pub fn is_lifted(&self, column: &str) -> bool {
        let mut own = self.curves.iter().filter(|curve| curve.added.is_none());
        own.any(|curve| curve.column == column && !curve.lift.is_none())
    }

    /// Whether the table `table` has the curve `curve`.
    pub fn draws(&self, table: usize, curve: usize) -> bool {
        self.curves.get(curve).is_some_and(|curve| curve.table == table)
    }

    /// The place of the curve `curve` among all that a person chose, also those that are not drawn: its colour stays while
    /// others are hidden.
    pub fn place_of(&self, curve: usize) -> usize {
        let own = || self.curves.iter().filter(|curve| curve.added.is_none()).count();
        let added = self.curves.get(curve).and_then(|curve| curve.added);
        added.map_or(curve, |place| own() + place)
    }

    /// Whether both draw the same curves from the same tables.
    pub fn is_same(&self, other: &Self) -> bool {
        let is_one = |(a, b): (&LaidTable, &LaidTable)| a.path == b.path && a.across == b.across && Arc::ptr_eq(&a.plain, &b.plain);
        self.curves == other.curves && self.tables.len() == other.tables.len() && self.tables.iter().zip(&other.tables).all(is_one)
    }
}

/// What [arrange] gives.
pub struct Arranged {
    /// `None` where the own table can't be drawn so.
    pub laid: Option<Laid>,
    /// The curves of other tables that are drawn: what a plot's spec has after its own curves.
    pub specs: Vec<CurveSpec>,
    /// What became of each of [Curves::added].
    pub standings: Vec<Standing>,
}

/// Lays the curves of `spec`, of the table `own`, and those that `curves` adds into one plot. `find` gives the table at a
/// path. It reads no rows.
///
/// A column that also lies across is not lifted: it would leave its own axis.
pub fn arrange(own: &Arc<dyn TableSource>, spec: &PlotSpec, curves: &Curves, find: impl Fn(&str) -> Found) -> Arranged {
    let mut axes = Axes::of(own.columns(), spec);
    let mut taken: BTreeSet<String> = own.columns().iter().map(|column| column.name.clone()).collect();
    let mut laid: Vec<LaidCurve> = spec.curves.iter().filter_map(|curve| own_curve(own.columns(), curve, &axes, curves)).collect();
    let mut tables = vec![(None, Arc::clone(own), axes.across().map(str::to_owned))];
    let mut specs = Vec::new();
    let mut standings = Vec::new();
    for (place, added) in curves.added().iter().enumerate() {
        let (source, across, unit) = match opened(added, find(&added.table), &axes) {
            Ok(opened) => opened,
            Err(standing) => {
                standings.push(standing);
                continue;
            }
        };
        axes.stand(added.side, &unit);
        let key = free(&mut taken, &added.name());
        specs.push(CurveSpec { column: key.clone(), side: added.side, drawn: added.drawn });
        laid.push(LaidCurve {
            table: tables.len(),
            added: Some(place),
            column: added.column.clone(),
            unit,
            key,
            side: added.side,
            lift: added.lift,
        });
        tables.push((Some(added.table.clone()), source, across));
        standings.push(Standing::Drawn);
    }
    let views = tables.into_iter().enumerate().map(|(at, (path, plain, across))| {
        let view = view(&plain, at, (axes.across(), across.as_deref()), &laid, &taken)?;
        Ok(LaidTable { path, view: Arc::new(view), plain, across })
    });
    let tables = views.collect::<Result<Vec<_>, DatasetError>>().ok();
    // a column the own table does not have: the plot says so by itself
    let is_whole = laid.len() == spec.curves.len() + specs.len();
    let laid = tables.filter(|_| is_whole).map(|tables| Laid { tables, curves: laid });
    Arranged { laid, specs, standings }
}

/// The table of `added`, its column that lies across and the unit of the curve, or why the curve is not drawn on `axes`.
fn opened(added: &Added, found: Found, axes: &Axes) -> Result<(Arc<dyn TableSource>, Option<String>, Unit), Standing> {
    let source = match found {
        Found::Opening => return Err(Standing::Opening),
        Found::Gone => return Err(Standing::Gone),
        Found::Failed(why) => return Err(Standing::Off(why)),
        Found::Open(_) if added.is_hidden => return Err(Standing::Hidden),
        Found::Open(source) => source,
    };
    let (across, unit) = axes.fit(added, source.columns()).map_err(Standing::Off)?;
    Ok((source, across, unit))
}

/// The curve `spec` of the own table; `None` where it has no such column of numbers.
fn own_curve(columns: &Columns, spec: &CurveSpec, axes: &Axes, curves: &Curves) -> Option<LaidCurve> {
    let column = columns.get(columns.find_number(&spec.column).ok()?).ok()?;
    let is_across = axes.across() == Some(spec.column.as_str());
    Some(LaidCurve {
        table: 0,
        added: None,
        column: column.name.clone(),
        unit: column.unit.clone(),
        key: column.name.clone(),
        side: spec.side,
        lift: if is_across {
            Lift::NONE
        } else {
            curves.lift(&Which::Own(column.name.clone()))
        },
    })
}

/// `name`, cut where it is long, with a number behind it where it is taken; it is taken then.
fn free(taken: &mut BTreeSet<String>, name: &str) -> String {
    let end = name.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|end| *end <= KEY_BYTES_MAX).last();
    let name = name.get(..end.unwrap_or(0)).unwrap_or_default();
    let numbered = (2_u32..).map(|number| format!("{name} {number}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    let free = names.find(|name| !taken.contains(name)).unwrap_or_default();
    taken.insert(free.clone());
    free
}

/// The first column of the view of the table `from`, the `at`th of the plot, and its place there: what lies `across`, or in the
/// own table the names of the rows.
fn first(from: &Columns, at: usize, across: (Option<&str>, Option<&str>)) -> Result<Option<(Column, ColumnIndex)>, DatasetError> {
    if let (Some(name), Some(real)) = across {
        let real = from.find_number(real)?;
        let column = Column::number(name, from.get(real)?.unit.symbol()).role(Role::Independent);
        return Ok(Some((column, real)));
    }
    let names = row_names(from).filter(|_| at == 0);
    Ok(names.map(|(place, label)| (label.clone(), place)))
}

/// The first label of the table: it names the rows.
fn row_names(from: &Columns) -> Option<(ColumnIndex, &Column)> {
    let mut columns = from.places().into_iter().zip(from.iter());
    columns.find(|(_, column)| column.role == Role::Label && !column.is_number())
}

/// The error of `curve` in its table `from`, as a column of the plot under a name not `taken`, with where its cells come from.
fn error_of(from: &Columns, curve: &LaidCurve, taken: &mut BTreeSet<String>) -> Result<Option<(Column, Cells)>, DatasetError> {
    let Some(error) = from.error_of(&curve.column) else {
        return Ok(None);
    };
    let name = free(taken, &format!("error of {}", curve.key));
    let column = Column::number(&name, from.get(error)?.unit.symbol()).role(Role::ErrorOf(curve.key.clone()));
    Ok(Some((column, Cells::Of(error, curve.lift.scale_alone()))))
}

/// The view of the table `plain`, the `at`th of the plot of `curves`. `across` is what the plot calls the column across, and
/// what the table does.
fn view(
    plain: &Arc<dyn TableSource>,
    at: usize,
    across: (Option<&str>, Option<&str>),
    curves: &[LaidCurve],
    taken: &BTreeSet<String>,
) -> Result<View, DatasetError> {
    let from = plain.columns();
    let mut taken = taken.clone();
    let mut columns: Vec<Column> = Vec::new();
    let mut cells = Vec::new();
    if let Some((column, place)) = first(from, at, across)? {
        columns.push(column);
        cells.push(Cells::Of(place, Lift::NONE));
    }
    for curve in curves {
        // the column across, drawn against itself, is here already
        if columns.iter().any(|column| column.name == curve.key) {
            continue;
        }
        columns.push(Column::number(&curve.key, curve.unit.symbol()));
        if curve.table != at {
            cells.push(Cells::Missing);
            continue;
        }
        cells.push(Cells::Of(from.find_number(&curve.column)?, curve.lift));
        if let Some((column, from)) = error_of(from, curve, &mut taken)? {
            columns.push(column);
            cells.push(from);
        }
    }
    Ok(View::new(Arc::clone(plain), Columns::new(columns)?, cells))
}
