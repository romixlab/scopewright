//! What a step made as columns beside those that went in, so that the plot of the table draws them all.
//!
//! What a column is drawn as follows from its relation to a column that went in, never from the step. The plot takes one
//! table: [laid] makes it in memory, with the rows of the input first, then those of tables with rows of their own, of bands
//! and of marks. A cell is missing where a column has nothing in a row.

mod found;
mod sheet;

use super::columns::{Given, column_at};
use crate::open::OpenTable;
use core::ops::{ControlFlow, Range};
use eventfull_dataset::{Column, ColumnIndex, DatasetError, Role, RowIndex, TableSource, scan};
use eventfull_dataset_view::{Across, AxisLook, CurveSpec, Drawn, PlotSpec, Side};
use eventfull_step_api::{Relation, RoleNeeded, Rows, StepInfoOwned};
use sheet::Sheet;
use sw_api::sw_data_api::CURVES_MAX;
use sw_data::steps::{Made, MadeTable};

/// The least part of the greatest input that a rest has: below it lies what rounding leaves.
const REST_MIN: f64 = 1e-9;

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
}

/// The columns of the table that a plot of the step has: that across, and those of numbers that go in.
pub(super) struct Axes {
    pub(super) across: Option<ColumnIndex>,
    pub(super) values: Vec<ColumnIndex>,
}

impl Axes {
    /// Across lies the column that went in as what was set, else the table's own; the other numbers are drawn over it.
    pub(super) fn new(table: &dyn TableSource, info: &StepInfoOwned, given: &[Given]) -> Self {
        let columns = table.columns();
        let needs_across = |input: u16, need: u16| {
            let need = info.inputs.get(usize::from(input)).and_then(|input| input.needs.get(usize::from(need)));
            need.is_some_and(|need| matches!(need.role, RoleNeeded::Independent))
        };
        let is_number = |at: &ColumnIndex| columns.get(*at).is_ok_and(Column::is_number);
        let all = || given.iter().flat_map(|given| given.columns.iter().map(|(at, need)| (given.input, *at, *need)));
        let asked = all().find(|(input, at, need)| needs_across(*input, *need) && is_number(at)).map(|(_, at, _)| at);
        let across = asked.or_else(|| columns.independent());
        let is_error = |at: &ColumnIndex| columns.get(*at).is_ok_and(|column| matches!(column.role, Role::ErrorOf(_)));
        let mut values = Vec::new();
        for (_, at, _) in all() {
            if Some(at) != across && is_number(&at) && !is_error(&at) && !values.contains(&at) {
                values.push(at);
            }
        }
        Self { across, values }
    }
}

impl Layers {
    /// The input alone, drawn from the table itself.
    pub(super) fn of_input(table: &OpenTable, info: &StepInfoOwned, given: &[Given]) -> Self {
        let axes = Axes::new(&*table.source, info, given);
        let columns = table.source.columns();
        let name = |at: ColumnIndex| columns.get(at).ok().map(|column| column.name.clone());
        let inputs = axes.values.iter().filter_map(|at| name(*at));
        Self {
            table: table.clone(),
            across: axes.across.and_then(name).map_or(Across::Rows, Across::Column),
            all: inputs.map(|column| Layer { kind: Kind::Input, column }).collect(),
            apart: Vec::new(),
        }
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
        for layer in &self.all {
            let old = shown.iter().find(|curve| curve.column == layer.column);
            let is_hidden = old.is_none() && was_there(layer);
            if !is_hidden && spec.curves.len() < CURVES_MAX {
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

/// What `made` holds, laid beside what went in. It reads the columns that went in: call it off the frame.
pub(super) fn laid(table: &OpenTable, info: &StepInfoOwned, given: &[Given], made: &Made) -> Result<Layers, DatasetError> {
    let source = &*table.source;
    let axes = Axes::new(source, info, given);
    let mut sheet = Sheet::new(source, &axes)?;
    let mut apart = Vec::new();
    for made in &made.tables {
        sheet.next_table();
        let is_laid = match made.rows {
            Rows::Of { .. } if has_new_axis(given, &axes, made) => along(&mut sheet, given, &axes, made)?,
            Rows::Of { table } if given.get(usize::from(table)).is_some() => beside(&mut sheet, given, made)?,
            Rows::Own { .. } => along(&mut sheet, given, &axes, made)?,
            Rows::Of { .. } | Rows::Unknown(_) => false,
        };
        if !is_laid {
            apart.push(sw_panels::shown_name(&made.name));
        }
    }
    sheet.rests(REST_MIN);
    found::bands(&mut sheet, given, &axes, &made.findings.bands);
    found::marks(&mut sheet, given, &axes, &made.findings.marks);
    sheet.layers(table, apart)
}

/// What a column of `relation` is drawn as, and the column that went in which it is about.
fn kind(relation: Relation, given: &[Given]) -> (Kind, Option<ColumnIndex>) {
    match relation {
        Relation::Replaces(at) => (Kind::Result, column_at(given, at)),
        Relation::TakenFrom(at) => (Kind::Taken, column_at(given, at)),
        Relation::Over(at) => (Kind::Over, column_at(given, at)),
        Relation::New | Relation::Unknown(_) => (Kind::Own, None),
    }
}

/// Whether `relation` puts a column in the place of the one across.
fn is_new_axis(relation: Relation, given: &[Given], axes: &Axes) -> bool {
    matches!(relation, Relation::Replaces(at) if axes.across.is_some() && column_at(given, at) == axes.across)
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

/// Lays the columns of `made`, whose rows are those of the input, beside it. Whether there was one.
fn beside(sheet: &mut Sheet, given: &[Given], made: &MadeTable) -> Result<bool, DatasetError> {
    let columns = columns_of(made)?;
    for (column, cells, relation) in &columns {
        let (kind, of) = kind(*relation, given);
        sheet.beside(kind, of, column, cells);
    }
    Ok(!columns.is_empty())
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
