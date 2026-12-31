//! A chart of the sciences in a table's tile, in the place of its plot (DATA-21): a fit, a spectrum, a voltammogram.
//!
//! Beside the chart stand its inputs, a column for each role and the settings of the kind, and what was read from it. The
//! chart is a document of `sw_chart_tables`, which the tile saves and `charts.read` takes too.

mod form;
mod menu;
pub(crate) mod others;
mod typed;
mod values;

pub(crate) use menu::{ABOUT, Chosen, title, ui as menu};

use crate::controls::{Act, Group, Item, Tool, picture};
use crate::open::OpenTable;
use crate::plot::{add_curve, has_fine_lines, heights, turn_fine_lines, view_group};
use crate::reading::{Reader, Reading};
use egui::{Context, ScrollArea, Ui};
use eventfull_store::Store;
use eventfull_timeline::input::input_map;
use others::Others;
use serde_json::Value;
use std::sync::{Arc, Weak};
use sw_chart_tables::{DocError, Field, Kind, Made, TableChart, Takes, field_title, kind_title};
use sw_panels::shown;
use ve_chart_ui::ChartView;
use ve_theme::props::{hint, notice};
use ve_theme::split::{Split, SplitState};
use ve_theme::{Tokens, Tone, UiExt as _};

/// The share of the inputs before the person moves the split.
const INPUTS_SHARE: f32 = 0.36;

/// What a chart tells the commands beside its document: what was read from it, or why there is no chart. Neither while it is
/// being computed.
#[derive(Debug, Default)]
pub(crate) struct Told {
    pub(crate) read: Option<Value>,
    pub(crate) problem: Option<String>,
}

/// Why there is no chart.
struct Fault {
    /// The input at fault, as `curves[2].y`; empty for the whole.
    input: String,
    why: String,
}

impl Fault {
    fn of(error: &DocError) -> Self {
        let input = error.field.strip_prefix("input.").unwrap_or(&error.field);
        Self { input: input.to_owned(), why: error.why.to_string() }
    }

    /// The input at fault and why, in a line.
    fn text(&self) -> String {
        let why = shown(&self.why);
        if self.input.is_empty() {
            why
        } else {
            format!("{}: {why}", shown(&self.input))
        }
    }
}

/// The chart of one kind of one table, with its inputs beside it.
pub(crate) struct KindView {
    table: OpenTable,
    chart: TableChart,
    /// `chart` as it is saved.
    json: String,
    others: Others,
    figure: Reading<Result<Made, Fault>>,
    /// The rows the table had when the chart was last asked for; `None` where it is to be asked for again.
    asked: Option<u64>,
    made: Option<Result<Made, Fault>>,
    /// What was read from the chart that was made.
    values: Option<Value>,
    view: ChartView,
    split: SplitState,
    is_folded: bool,
}

impl KindView {
    /// `chart` of `table`, read through `reader`; `project` holds the other tables it may take columns of.
    pub(crate) fn new(reader: Reader, (table, project): (OpenTable, Option<Weak<Store>>), chart: TableChart) -> Self {
        let chart = chart.of_table(&table.at.path.0);
        Self {
            json: chart.json(),
            view: view_of(chart.kind()),
            table,
            chart,
            others: Others::new(&reader, project),
            figure: Reading::new(reader),
            asked: None,
            made: None,
            values: None,
            split: SplitState::default(),
            is_folded: false,
        }
    }

    /// Shows the same chart of `table`, which `project` holds; an input that names a column it lacks says so.
    pub(crate) fn set_table(&mut self, reader: &Reader, (table, project): (OpenTable, Option<Weak<Store>>)) {
        self.others = Others::new(reader, project);
        self.chart = self.chart.clone().of_table(&table.at.path.0);
        self.json = self.chart.json();
        self.table = table;
        self.asked = None;
    }

    /// A copy of the chart alone for a picture, of the same part of its axes. `table` and `project` are its own.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn still(&self, reader: Reader, of: (OpenTable, Option<Weak<Store>>)) -> Self {
        let mut still = Self::new(reader, of, self.chart.clone());
        still.view = view_of(still.chart.kind());
        still.view.set_view(self.view.view().clone());
        still
    }

    /// Computes the chart again for the next picture.
    ///
    /// # Errors
    ///
    /// In words, when an input is missing.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn begin_still(&mut self) -> Result<(), String> {
        let missing = self.chart.missing();
        if !missing.is_empty() {
            return Err(needs(&missing));
        }
        (self.asked, self.made) = (None, None);
        Ok(())
    }

    /// Draws the chart alone in `ui`; whether it is there. It is computed once for a picture, also while its table grows.
    ///
    /// # Errors
    ///
    /// In words, when there is no chart of these inputs.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn draw_still(&mut self, ui: &mut Ui) -> Result<bool, String> {
        if self.made.is_none() {
            self.read();
        }
        match &self.made {
            None => Ok(false),
            Some(Err(fault)) => Err(fault.text()),
            Some(Ok(_)) => {
                self.drawn(ui);
                Ok(true)
            }
        }
    }

    /// What it shows.
    pub(crate) fn chart(&self) -> &TableChart {
        &self.chart
    }

    /// The data of the project changed: a chart that takes columns of other tables is made again.
    pub(crate) fn look_again(&mut self) {
        self.others.look_again();
        if !self.chart.other_tables().is_empty() {
            self.asked = None;
        }
    }

    /// What it tells the commands.
    pub(crate) fn told(&self) -> Told {
        let missing = self.chart.missing();
        if !missing.is_empty() {
            return Told { read: None, problem: Some(needs(&missing)) };
        }
        if self.asked.is_none() || self.figure.is_reading() {
            return Told::default();
        }
        let fault = self.made.as_ref().and_then(|made| made.as_ref().err());
        Told {
            read: self.values.clone().filter(|_| fault.is_none()),
            problem: fault.map(Fault::text),
        }
    }

    /// What it shows as the tile saves it.
    pub(crate) fn json(&self) -> &str {
        &self.json
    }

    /// The button that folds the inputs, for the bar over the chart.
    pub(crate) fn inputs_item(&self) -> Item {
        let does = "The columns, the settings and the values beside the chart. Folded, their room goes to the chart.";
        let name = if self.is_folded { "Show the inputs" } else { "Fold the inputs" };
        Item::new((Tool::Inputs, Act::Toggle(!self.is_folded)), picture::INPUTS, name, does)
    }

    /// The groups of the chart. What only a plot of columns can do is off with the reason.
    pub(crate) fn groups(&self, ctx: &Context) -> Vec<Group> {
        let lifts = || Some("this kind of chart draws its values as they are. Choose Plot of columns for that.".to_owned());
        let add = Some("this kind of chart takes its columns from its inputs.".to_owned());
        let fit = self.view.view().is_whole().then(|| "every axis fits already. Zoom or pan first.".to_owned());
        vec![add_curve(add), heights([lifts(), lifts(), lifts()]), view_group(ctx, fit, None)]
    }

    /// Does what `tool` stands for, if it is one of the chart's.
    pub(crate) fn pick(&mut self, ctx: &Context, tool: Tool) {
        match tool {
            Tool::Inputs => self.is_folded = !self.is_folded,
            Tool::FitAll => {
                let mut view = self.view.view().clone();
                view.show_whole();
                self.view.set_view(view);
            }
            Tool::FineLines => turn_fine_lines(ctx),
            _ => {}
        }
    }

    /// A frame of the chart in the room `ui` has; never waits.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        self.read();
        if self.is_folded {
            self.drawn(ui);
            return;
        }
        let mut wanted = self.chart.clone();
        let mut split = self.split;
        let least_points = Tokens::of_ui(ui).chrome.panel_header * 5.0;
        // the split takes both sides at once, and only one of them changes the view
        let (table, made, is_reading) = (&self.table, &self.made, self.figure.is_reading());
        let (view, missing) = (&mut self.view, self.chart.missing());
        let (others, used) = (&mut self.others, self.chart.other_tables());
        Split::horizontal(ui.scope_id().with("kind split"))
            .names("the inputs", "the chart")
            .default_ratio(INPUTS_SHARE)
            .min_sizes(least_points, least_points)
            .show(
                ui,
                &mut split,
                |ui| beside(ui, (&mut wanted, others, &used), (table, made.as_ref(), is_reading)),
                |ui| {
                    drawn(ui, view, (table, made.as_ref(), &missing));
                },
            );
        self.split = split;
        if wanted != self.chart {
            self.set(wanted);
        }
    }

    fn drawn(&mut self, ui: &mut Ui) {
        drawn(ui, &mut self.view, (&self.table, self.made.as_ref(), &self.chart.missing()));
    }

    /// Shows `chart`, of the same kind. What was zoomed stays, unless other columns are drawn.
    fn set(&mut self, chart: TableChart) {
        if columns_of(&chart) != columns_of(&self.chart) {
            self.view = view_of(chart.kind());
        }
        self.json = chart.json();
        self.chart = chart;
        self.asked = None;
    }

    /// Asks for the chart where another one is wanted or rows came, and takes the one that is there.
    fn read(&mut self) {
        self.others.read(&self.chart.other_tables());
        let rows = self.table.source.row_count().get();
        if !self.chart.missing().is_empty() {
            (self.asked, self.made) = (None, None);
        } else if self.asked != Some(rows) {
            self.asked = Some(rows);
            let (chart, source) = (self.chart.clone(), Arc::clone(&self.table.source));
            let project = self.others.project();
            let find = move |path: &str| others::find(project.as_ref(), path);
            self.figure.ask(move || Ok(chart.make(&source, find).map_err(|error| Fault::of(&error))));
        }
        match self.figure.poll() {
            // one that was asked for before an input was taken away
            Some(_) if self.asked.is_none() => {}
            Some(Ok(made)) => {
                self.values = made.as_ref().ok().and_then(|made| serde_json::to_value(&made.read).ok());
                self.made = Some(made);
            }
            Some(Err(why)) => self.made = Some(Err(Fault { input: String::new(), why })),
            None => {}
        }
    }
}

/// That a chart lacks the inputs `missing`.
fn needs(missing: &[Field]) -> String {
    let names: Vec<_> = missing.iter().map(field_title).collect();
    format!("The chart needs {}: give it at the inputs.", names.join(", "))
}

fn view_of(kind: &Kind) -> ChartView {
    // the bar over the tile has its fit and its fine lines
    ChartView::new(("kind", kind.name)).without_controls()
}

/// The inputs of `chart` that say which columns are drawn.
fn columns_of(chart: &TableChart) -> Vec<Option<&Value>> {
    let of_columns = |field: &Field| matches!(field.takes(), Takes::Column | Takes::Measured | Takes::List(_));
    let fields = chart.kind().fields().filter(of_columns);
    fields.map(|field| chart.input().and_then(|input| input.get(field.name()))).collect()
}

/// The inputs of `wanted` to change, and below them what was read from the chart.
fn beside(
    ui: &mut Ui,
    (wanted, others, used): (&mut TableChart, &mut Others, &[&str]),
    (table, made, is_reading): (&OpenTable, Option<&Result<Made, Fault>>, bool),
) {
    ScrollArea::vertical().id_salt("kind inputs").auto_shrink([false, false]).show(ui, |ui| {
        let fault = made.and_then(|made| made.as_ref().err());
        form::ui(ui, wanted, (table.source.columns(), others.opened()), fault);
        others.ui(ui, used, &table.at.path.0);
        ui.section_header("Read from it", "The values that this kind of chart reads from the table, with their errors.");
        match made {
            Some(Ok(made)) => values::ui(ui, made, wanted),
            _ if is_reading => drop(hint(ui, "Computing\u{2026}")),
            _ => drop(hint(ui, "The values stand here once there is a chart.")),
        }
    });
}

/// The chart, or why there is none.
fn drawn(ui: &mut Ui, view: &mut ChartView, (table, made, missing): (&OpenTable, Option<&Result<Made, Fault>>, &[Field])) {
    if !missing.is_empty() {
        hint(ui, needs(missing));
        return;
    }
    match made {
        None => drop(hint(ui, "Computing\u{2026}")),
        Some(Err(fault)) => {
            notice(ui, Tone::Crit, format!("No chart. {}", fault.text()));
        }
        Some(Ok(made)) => {
            view.set_name(format!("{} of {}", kind_title(made.kind), table.name()));
            let keys = input_map(ui.ctx());
            view.set_wheel_keys(keys.wheel, keys.strips);
            let mut shown = view.view().clone();
            shown.fine_lines = Some(has_fine_lines(ui.ctx()));
            view.set_view(shown);
            if let Some(error) = sw_panels::puck::chart(ui, view, |ui, view| view.show(ui, &made.chart)).error {
                notice(ui, Tone::Crit, format!("The chart cannot be drawn: {error}"));
            }
        }
    }
}
