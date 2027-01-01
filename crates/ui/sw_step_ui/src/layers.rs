//! What a step made as columns beside those that went in, so that the plot of the table draws them all.
//!
//! What a column is drawn as follows from its relation to a column that went in, never from the step. The plot takes one
//! table: [laid] makes it in memory, with the rows of the first table that goes in first, then those of the further ones, of
//! tables with rows of their own, of bands and of marks. A cell is missing where a column has nothing in a row.

mod found;
mod sheet;

use super::columns::{Given, column_at};
use super::tables::{TableId, Tables};
use core::ops::{ControlFlow, Range};
use eventfull_dataset::{Column, ColumnIndex, DatasetError, Role, RowIndex, TableSource, Unit, scan};
use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotSpec, Side};
use eventfull_step_api::{FindingsOwned, Relation, RoleNeeded, Rows, StepInfoOwned};
use sheet::{About, Sheet};
use sw_api::sw_data_api::CURVES_MAX;
use sw_plot_ui::OpenTable;
use sw_step_run::{Made, MadeTable};

/// The least part of the greatest input that a rest has: below it lies what rounding leaves.
const REST_MIN: f64 = 1e-9;
/// Most cells that the tables going in have in the plot, 160 MB of numbers: each column has a cell for each row of them all.
const CELLS_MAX: u64 = 20_000_000;

/// What a layer is to the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Input,
    Taken,
    Result,
    Over,
    Own,
    Rest,
    Bands,
    Marks,
}

impl Kind {
    /// What the name of its curve begins with; the input keeps its own.
    const fn prefix(self) -> &'static str {
        match self {
            Self::Input => "",
            Self::Taken => "Taken away: ",
            Self::Result => "Result: ",
            Self::Over => "Over it: ",
            Self::Own => "New: ",
            Self::Rest => "Rest: ",
            Self::Bands => "Bands: ",
            Self::Marks => "Marks: ",
        }
    }

    /// What it is, for a tooltip.
    pub(super) const fn about(self) -> &'static str {
        match self {
            Self::Input => "What went into the step.",
            Self::Taken => "The part of the input that the step takes away.",
            Self::Result => "What the step puts in the place of the input.",
            Self::Over => "What the step lays over the input, such as a fitted curve.",
            Self::Own => "A result of its own.",
            Self::Rest => "The input less the result and what was taken away: what the step leaves unexplained.",
            Self::Bands => "The bands found: the height of each at its place, and its width at half the height.",
            Self::Marks => "The places and stretches found.",
        }
    }

    const fn drawn(self) -> Drawn {
        match self {
            Self::Marks => Drawn::Points,
            _ => Drawn::Line,
        }
    }
}

/// A curve that can be shown or hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Layer {
    pub(super) kind: Kind,
    /// The name of its column in the table of the layers.
    pub(super) column: String,
}

/// The curves of a step and the table they are columns of.
#[derive(Clone)]
pub(super) struct Layers {
    pub(super) table: OpenTable,
    across: Across,
    pub(super) all: Vec<Layer>,
    /// The tables that came out and can't be laid over the input, by name.
    pub(super) apart: Vec<String>,
    /// The tables that go in and are not in the plot, each with the reason in a sentence.
    pub(super) off: Vec<(TableId, String)>,
}

/// The columns of a table that a plot of the step has: that across, and those of numbers that go in.
pub(super) struct Line {
    pub(super) table: TableId,
    pub(super) across: Option<ColumnIndex>,
    pub(super) values: Vec<ColumnIndex>,
    /// What a place of the table is multiplied by to be in the unit of the first table's axis.
    pub(super) factor: f64,
}

impl Line {
    /// Across lies the column that went in as what was set, else the table's own; the other numbers are drawn over it.
    fn new((table, source): (TableId, &dyn TableSource), info: &StepInfoOwned, given: &[Given]) -> Self {
        let columns = source.columns();
        let needs_across = |input: u16, need: u16| {
            let need = info.inputs.get(usize::from(input)).and_then(|input| input.needs.get(usize::from(need)));
            need.is_some_and(|need| matches!(need.role, RoleNeeded::Independent))
        };
        let is_number = |at: &ColumnIndex| columns.get(*at).is_ok_and(Column::is_number);
        let own = || given.iter().filter(|given| given.table == table);
        let all = || own().flat_map(|given| given.columns.iter().map(|(at, need)| (given.input, *at, *need)));
        let asked = all().find(|(input, at, need)| needs_across(*input, *need) && is_number(at)).map(|(_, at, _)| at);
        let across = asked.or_else(|| columns.independent());
        let is_error = |at: &ColumnIndex| columns.get(*at).is_ok_and(|column| matches!(column.role, Role::ErrorOf(_)));
        let mut values = Vec::new();
        for (_, at, _) in all() {
            if Some(at) != across && is_number(&at) && !is_error(&at) && !values.contains(&at) {
                values.push(at);
            }
        }
        Self { table, across, values, factor: 1.0 }
    }

    /// The table and the column across.
    pub(super) fn axis(&self) -> Option<(TableId, ColumnIndex)> {
        self.across.map(|at| (self.table, at))
    }

    /// The cells of the line in a plot where all tables have `rows` rows together.
    fn cells(&self, rows: u64) -> u64 {
        rows.saturating_mul(self.values.len() as u64 + 1)
    }
}

/// The lines of the tables that go in.
pub(super) struct Axes {
    /// That of the first table, along whose axis all others lie.
    pub(super) main: Line,
    pub(super) further: Vec<Line>,
    /// The tables that can't lie along that axis, each with the reason in a sentence.
    off: Vec<(TableId, String)>,
}

impl Axes {
    /// The lines of the `tables` that are `given`. `None` without a table.
    pub(super) fn new(tables: &Tables, info: &StepInfoOwned, given: &[Given]) -> Option<Self> {
        let mut ids: Vec<TableId> = Vec::new();
        for given in given {
            if !ids.contains(&given.table) {
                ids.push(given.table);
            }
        }
        let first = ids.first().copied().or_else(|| tables.first().map(|taken| taken.id))?;
        let source = &*tables.get(first)?.source;
        let main = Line::new((first, source), info, given);
        let unit = main.across.and_then(|at| source.columns().get(at).ok()).map(|column| &column.unit);
        let mut rows = source.row_count().get();
        let mut cells = main.cells(rows);
        let (mut further, mut off) = (Vec::new(), Vec::new());
        for id in ids.into_iter().skip(1) {
            let Some(table) = tables.get(id) else { continue };
            let line = Line::new((id, &*table.source), info, given);
            let own = line.across.and_then(|at| table.source.columns().get(at).ok()).map(|column| &column.unit);
            let more = rows.saturating_add(table.source.row_count().get());
            let all = cells.saturating_add(line.cells(more));
            match factor(own, unit) {
                Err(why) => off.push((id, why)),
                Ok(_) if all > CELLS_MAX => off.push((id, "It has too many rows for the plot beside the others.".to_owned())),
                Ok(factor) => {
                    (rows, cells) = (more, all);
                    further.push(Line { factor, ..line });
                }
            }
        }
        Some(Self { main, further, off })
    }

    /// Every line, that of the first table first.
    pub(super) fn lines(&self) -> impl Iterator<Item = &Line> {
        core::iter::once(&self.main).chain(&self.further)
    }

    /// Whether `at` is the column across of its table.
    fn has_across(&self, at: Option<(TableId, ColumnIndex)>) -> bool {
        at.is_some() && self.lines().any(|line| line.axis() == at)
    }
}

/// What a place in `own` is multiplied by to be in the unit `first` of the first table's axis, or why it can't be.
fn factor(own: Option<&Unit>, first: Option<&Unit>) -> Result<f64, String> {
    let Some(first) = first else {
        return Err("It is not in the plot: the first table has no column for the axis.".to_owned());
    };
    let Some(own) = own else {
        return Err("It is not in the plot: it has no column for the axis.".to_owned());
    };
    own.factor_to(first).ok_or_else(|| {
        let [own, first] = [own, first].map(|unit| sw_panels::shown_name(unit.symbol()));
        format!("It is not in the plot: its axis is in \"{own}\", and that of the first table in \"{first}\".")
    })
}

impl Layers {
    /// The first of `tables` alone, drawn from the table itself. `None` without a table.
    pub(super) fn of_first(tables: &Tables, info: &StepInfoOwned, given: &[Given]) -> Option<Self> {
        let Axes { main, .. } = Axes::new(tables, info, given)?;
        let table = tables.get(main.table)?;
        let columns = table.source.columns();
        let name = |at: ColumnIndex| columns.get(at).ok().map(|column| column.name.clone());
        let inputs = main.values.iter().filter_map(|at| name(*at));
        Some(Self {
            table: table.clone(),
            across: main.across.and_then(name).map_or(Across::Rows, Across::Column),
            all: inputs.map(|column| Layer { kind: Kind::Input, column }).collect(),
            apart: Vec::new(),
            off: Vec::new(),
        })
    }

    /// Why the hidden `layer` can't be shown, or the shown one hidden, in the plot of `spec`; `None` where it can.
    pub(super) fn refusal(&self, spec: &PlotSpec, layer: &Layer) -> Option<String> {
        if spec.curves.iter().any(|curve| curve.column == layer.column) {
            return (spec.curves.len() == 1).then(|| "the plot needs one curve. Show another one first.".to_owned());
        }
        if spec.curves.len() >= CURVES_MAX {
            return Some(format!("the plot has {CURVES_MAX} curves, the most it can have. Hide one first."));
        }
        let is_free = self.side(spec, &layer.column).is_some();
        (!is_free).then(|| "both axes have other units. Hide the curves of one axis first.".to_owned())
    }

    /// Shows `layer` in `spec`, or hides it where it is shown.
    pub(super) fn toggle(&self, spec: &mut PlotSpec, layer: &Layer) {
        let before = spec.curves.len();
        spec.curves.retain(|curve| curve.column != layer.column);
        if spec.curves.len() == before
            && let Some(side) = self.side(spec, &layer.column)
        {
            spec.curves.push(CurveSpec { column: layer.column.clone(), side, drawn: layer.kind.drawn() });
        }
    }

    /// The axis with room for `column` beside the curves of `spec`.
    fn side(&self, spec: &PlotSpec, column: &str) -> Option<Side> {
        let columns = self.table.source.columns();
        [Side::Left, Side::Right].into_iter().find(|side| spec.takes(columns, column, *side).is_ok())
    }

    /// How the plot shows these layers after it showed `before` by `spec`: what the person hid or drew otherwise stays so,
    /// and what is new is shown while there is room.
    pub(super) fn spec(&self, before: Option<(&Self, &PlotSpec)>) -> PlotSpec {
        let mut spec = before.map_or_else(PlotSpec::default, |(_, spec)| spec.clone());
        let shown = core::mem::take(&mut spec.curves);
        self.set_across(&mut spec, before.map(|(layers, _)| layers));
        let was_there = |layer: &Layer| before.is_some_and(|(layers, _)| layers.all.iter().any(|old| old.column == layer.column));
        let made = self.all.iter().filter(|layer| layer.kind != Kind::Input).count();
        for layer in &self.all {
            let old = shown.iter().find(|curve| curve.column == layer.column);
            let is_hidden = old.is_none() && was_there(layer);
            // the curves of many tables leave room for what the step made of them
            let most = if layer.kind == Kind::Input {
                CURVES_MAX.saturating_sub(made).max(1)
            } else {
                CURVES_MAX
            };
            if !is_hidden && spec.curves.len() < most {
                self.show(&mut spec, layer, old);
            }
        }
        if spec.curves.is_empty()
            && let Some(first) = self.all.first()
        {
            self.toggle(&mut spec, first);
        }
        spec
    }

    /// Lets `spec`, which showed the layers `before`, go along the axis of these.
    fn set_across(&self, spec: &mut PlotSpec, before: Option<&Self>) {
        // an axis the person chose stays, unless the step goes along another column now
        let is_same_step = before.is_some_and(|layers| layers.across == self.across);
        let is_there = match &spec.across {
            Across::Rows => true,
            Across::Column(name) => self.table.source.columns().find_number(name).is_ok(),
        };
        let is_kept = is_same_step && is_there;
        if !is_kept {
            spec.across = self.across.clone();
            spec.bottom = AxisLook::default();
        }
    }

    /// Shows `layer` in `spec` as the curve `old` of it was drawn, or anew where that does not fit any more.
    fn show(&self, spec: &mut PlotSpec, layer: &Layer, old: Option<&CurveSpec>) {
        let columns = self.table.source.columns();
        match old.filter(|old| spec.takes(columns, &old.column, old.side).is_ok()) {
            Some(curve) => spec.curves.push(curve.clone()),
            None => self.toggle(spec, layer),
        }
    }
}

/// The numbers of the column at `at` in `rows`, a part of the table at a time.
fn numbers(source: &dyn TableSource, at: ColumnIndex, rows: Range<RowIndex>) -> Result<Vec<f64>, DatasetError> {
    let mut all = Vec::new();
    scan(source, &[at], rows, |page| {
        all.extend_from_slice(page.numbers(at).unwrap_or_default());
        ControlFlow::Continue(())
    })?;
    Ok(all)
}

/// The tables that go in, before anything is made of them. It reads their columns: call it off the frame.
pub(super) fn inputs(tables: &Tables, info: &StepInfoOwned, given: &[Given]) -> Result<Layers, DatasetError> {
    laid(tables, info, given, &Made { tables: Vec::new(), findings: FindingsOwned::default() })
}

/// What `made` holds, laid beside what went in. It reads the columns that went in: call it off the frame.
pub(super) fn laid(tables: &Tables, info: &StepInfoOwned, given: &[Given], made: &Made) -> Result<Layers, DatasetError> {
    let axes = Axes::new(tables, info, given).expect("a view has a table");
    let mut sheet = Sheet::new(tables, &axes)?;
    let mut apart = Vec::new();
    for made in &made.tables {
        sheet.next_table();
        if !lay(&mut sheet, given, &axes, made)? {
            apart.push(sw_panels::shown_name(&made.name));
        }
    }
    sheet.rests(REST_MIN);
    found::bands(&mut sheet, given, &axes, &made.findings.bands);
    found::marks(&mut sheet, given, &axes, &made.findings.marks);
    let main = tables.get(axes.main.table).expect("the axes are of tables of the view");
    let layers = sheet.layers(main, apart)?;
    Ok(Layers { off: axes.off, ..layers })
}

/// Lays `made` where its rows go: beside the table they are of, or along the axis. Whether it is in the plot.
fn lay(sheet: &mut Sheet, given: &[Given], axes: &Axes, made: &MadeTable) -> Result<bool, DatasetError> {
    match made.rows {
        Rows::Of { .. } if has_new_axis(given, axes, made) => along(sheet, given, axes, made),
        Rows::Of { table } => match given.get(usize::from(table)) {
            Some(of) => beside(sheet, given, (of.table, made)),
            None => Ok(false),
        },
        Rows::Own { .. } => along(sheet, given, axes, made),
        Rows::Unknown(_) => Ok(false),
    }
}

/// What a column of `relation` is drawn as, and the column that went in which it is about.
fn kind(relation: Relation, given: &[Given]) -> About {
    match relation {
        Relation::Replaces(at) => (Kind::Result, column_at(given, at)),
        Relation::TakenFrom(at) => (Kind::Taken, column_at(given, at)),
        Relation::Over(at) => (Kind::Over, column_at(given, at)),
        Relation::New | Relation::Unknown(_) => (Kind::Own, None),
    }
}

/// Whether `relation` puts a column in the place of the one across in its table.
fn is_new_axis(relation: Relation, given: &[Given], axes: &Axes) -> bool {
    matches!(relation, Relation::Replaces(at) if axes.has_across(column_at(given, at)))
}

/// Whether the rows of `made` lie at other places than those of the input, as after a shift.
fn has_new_axis(given: &[Given], axes: &Axes, made: &MadeTable) -> bool {
    made.relations.iter().any(|relation| is_new_axis(*relation, given, axes))
}

/// The columns of numbers of `made`, each with its cells and its relation.
fn columns_of(made: &MadeTable) -> Result<Vec<(&Column, &[f64], Relation)>, DatasetError> {
    let mut found = Vec::new();
    let columns = made.table.columns();
    for ((at, column), relation) in columns.places().into_iter().zip(columns).zip(&made.relations) {
        if let Some(cells) = made.table.cells(at)?.numbers() {
            found.push((column, cells, *relation));
        }
    }
    Ok(found)
}

/// Lays the columns of `made`, whose rows are those of `table`, beside it. Whether there was one and the table is in
/// the plot.
fn beside(sheet: &mut Sheet, given: &[Given], (table, made): (TableId, &MadeTable)) -> Result<bool, DatasetError> {
    let columns = columns_of(made)?;
    let is_empty = columns.is_empty();
    let laid = columns.into_iter().map(|(column, cells, relation)| (kind(relation, given), column, cells));
    Ok(sheet.beside(table, laid) && !is_empty)
}

/// Lays the columns of `made`, which has rows of its own, along the axis of the input. Whether it has a column that goes
/// along that axis.
fn along(sheet: &mut Sheet, given: &[Given], axes: &Axes, made: &MadeTable) -> Result<bool, DatasetError> {
    let columns = columns_of(made)?;
    let place = columns.iter().position(|(_, _, relation)| is_new_axis(*relation, given, axes));
    let place = place.or_else(|| columns.iter().position(|(column, _, _)| column.role == Role::Independent));
    let Some((across, places, _)) = place.and_then(|place| columns.get(place)) else {
        return Ok(false);
    };
    let Some(from) = sheet.append(&across.unit, places) else {
        return Ok(false);
    };
    for (at, (column, cells, relation)) in columns.iter().enumerate() {
        if Some(at) != place {
            let (kind, _) = kind(*relation, given);
            sheet.after(kind, column, from, cells);
        }
    }
    Ok(columns.len() > 1)
}

#[cfg(test)]
mod tests;
