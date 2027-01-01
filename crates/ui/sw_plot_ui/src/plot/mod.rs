//! A table's plot (DATA-5).
//!
//! What is read ([PlotData](eventfull_dataset_view::PlotData)) goes through a [Reading]; a frame only lays it out anew,
//! so a zoom moves what is there at once and the points between come when they are read.

mod added;
mod bars;
mod beside;
mod chart;
mod clear;
mod controls;
mod drawn;
mod edit;
mod fine;
mod hands;
mod legend;
mod menu;
mod names;
mod notes;
mod pins;
mod pointed;
mod read;
mod shown;
#[cfg(not(target_arch = "wasm32"))]
mod still;
mod words;

pub(crate) use controls::{add_curve, has_fine_lines, heights, turn_fine_lines, view as view_group};
pub use drawn::{Drawn, DrawnFields, DrawnOn, drawing_has_keys};
pub(crate) use legend::{Rest, Tick, Ticks};
pub use pointed::{point_at_row, pointed_row};
#[cfg(not(target_arch = "wasm32"))]
pub use still::StillPlot;

use crate::open::OpenTable;
use crate::picked::Picked;
use crate::reading::{Reader, Reading};
use beside::Beside;
use chart::PlotChart;
use drawn::Drawing;
use edit::Change;
use egui::{Id, Rect, Ui, Vec2, vec2};
use eventfull_dataset::{RowSet, TableState};
use eventfull_dataset_view::{Area, PlotSpec};
use eventfull_store::Store;
use legend::Placed;
use pins::Pins;
use read::{Reads, Scene, Tables};
use std::sync::{Arc, Weak};
use std::time::Duration;
use sw_api::sw_api_types::DataRefOwned;
use sw_plot_curves::first_plot;
use ve_chart::{AxisSide, View};
use ve_chart_ui::{ChartView, Drag};
use ve_theme::Tip;

/// How often a table that grows is looked at for new rows.
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// Another table drawn under a plot's own.
#[derive(Debug, Clone)]
pub struct Overlay {
    /// What the legend calls it: `85 °C`, not the name of a file.
    pub legend: String,
    /// The table; its columns have the names of the plot's own.
    pub table: OpenTable,
}

/// The size of the marks taken for the first frame, in points.
const MARKS: Vec2 = vec2(400.0, 200.0);

/// The view of a plot: a drag moves it, Shift draws a box, the wheel zooms what lies across.
fn chart_view() -> ChartView {
    let mut view = ChartView::new("plot").without_controls().zooms(&[AxisSide::Across]).on_drag(Drag::Pan);
    view.set_view(View::open());
    view
}

/// The rows a box held in one table.
struct Boxed {
    at: DataRefOwned,
    rows: Arc<RowSet>,
    /// Whether what was picked before stays beside them.
    adds: bool,
    /// What was picked when `after` was made of it.
    before: Picked,
    /// What is to be picked.
    after: Picked,
}

impl Boxed {
    /// Joins `rows` to `before`. It takes a while for many stretches, so it is done off the frame.
    fn new(at: DataRefOwned, rows: Arc<RowSet>, adds: bool, before: Picked) -> Self {
        let mut after = before.clone();
        if !adds {
            after.clear_rows();
        }
        after.add_all(rows.ranges().iter().cloned());
        Self { at, rows, adds, before, after }
    }
}

/// The plot of a table, with the axes, the zoom and the menus a person works with. Its picks are the
/// [Picked](crate::Picked) of the table, shared with its rows.
pub struct PlotView {
    table: OpenTable,
    spec: Option<PlotSpec>,
    /// Why the spec does not fit the table.
    fault: Option<String>,
    /// What the legend calls the table where others lie under it.
    own: String,
    overlays: Vec<Overlay>,
    /// The curves of other tables, and how each curve is scaled and shifted.
    beside: Beside,
    /// The table and those of the overlays that can be drawn so.
    tables: Arc<Tables>,
    /// The overlays that can't, in words.
    left_out: Vec<String>,
    reads: Reads,
    picks: Reading<Vec<Boxed>>,
    /// What was picked in each table in the last frame, and how many rows that is.
    counted: (Vec<Picked>, u64),
    /// The cells of the row under the pointer, and of the rows picked.
    pointed: Pins,
    picked: Pins,
    view: ChartView,
    /// The chart of what was shown last.
    chart: Option<PlotChart>,
    /// The size of the area of the marks in the last frame, in points.
    marks: Vec2,
    /// What a person draws on the axis across; `None` where nothing is to be drawn.
    drawing: Option<Drawing>,
    /// The chart of the last frame: the buttons at the names of its axes are found by it.
    chart_id: Option<Id>,
    /// How many lines the notes took in the last frame.
    notes: usize,
    /// What the bar over the plot asked for: made with what the plot itself asks for in the same frame.
    pending: Vec<Change>,
    /// Where the legend stands in the chart.
    legend: Placed,
    /// The tables of a family, which the legend has a tick for.
    ticks: Option<Ticks>,
    /// The table whose tick was clicked.
    ticked: Option<usize>,
    /// Where the plot with its labels lay in the last frame.
    lies: Option<Rect>,
    /// Whether a button is held that was pressed on the plot.
    is_pressed: bool,
}

impl PlotView {
    /// The plot of `table` that its columns' roles choose ([first_plot]), read through `reader`. A table without two
    /// columns to plot shows a sentence that says so.
    pub fn new(reader: Reader, table: OpenTable) -> Self {
        let spec = first_plot(table.source.columns()).ok();
        let (tables, _) = Tables::new(table.clone(), "", &[], None);
        Self {
            table,
            spec,
            fault: None,
            own: String::new(),
            overlays: Vec::new(),
            beside: Beside::new(reader.clone(), None),
            tables: Arc::new(tables),
            left_out: Vec::new(),
            reads: Reads::new(reader.clone()),
            picks: Reading::new(reader.clone()),
            counted: (Vec::new(), 0),
            pointed: Pins::new(reader.clone()),
            picked: Pins::new(reader),
            view: chart_view(),
            chart: None,
            marks: MARKS,
            drawing: None,
            chart_id: None,
            notes: 0,
            pending: Vec::new(),
            legend: Placed::default(),
            ticks: None,
            ticked: None,
            lies: None,
            is_pressed: false,
        }
    }

    /// What it shows, as a layout keeps it; `None` while there is nothing to plot.
    ///
    /// [PlotSpec::overlay] is empty here: the tables under it are those of [Self::set_overlays].
    pub fn spec(&self) -> Option<&PlotSpec> {
        self.spec.as_ref()
    }

    /// Shows `spec`. One that does not fit the table's columns is shown as a sentence that says why.
    pub fn set_spec(&mut self, spec: PlotSpec) {
        let mut spec = PlotSpec { overlay: Vec::new(), ..spec };
        edit::sane(&mut spec);
        if self.spec.as_ref() != Some(&spec) {
            self.spec = Some(spec);
            self.fit_tables();
        }
    }

    /// Draws `overlays` under the table, in this order, which the legend calls `own`: a family has `25 °C` over `60 °C`
    /// and `85 °C`. With none the legend names the columns alone again.
    ///
    /// Giving the same ones again costs nothing, so a caller may do it each frame.
    pub fn set_overlays(&mut self, own: String, overlays: Vec<Overlay>) {
        if self.own != own || !read::is_same(&self.overlays, &overlays) {
            self.own = own;
            self.overlays = overlays;
            self.fit_tables();
        }
    }

    /// The tables of `project` can be drawn in it too. The same one again is looked at anew.
    pub fn set_project(&mut self, project: Option<Weak<Store>>) {
        self.beside.set_project(project);
    }

    /// The data of the project changed: the other tables are opened again.
    pub fn look_again(&mut self) {
        self.beside.others.look_again();
    }

    /// Shows the plot of the document `json`, that of [Self::kept]; one that can't be read is kept and named under the plot.
    pub fn set_kept(&mut self, json: &str) {
        if json.is_empty() {
            return;
        }
        if let Some(mut spec) = self.beside.plan.read(json) {
            edit::sane(&mut spec);
            self.spec = Some(spec);
        }
        self.fit_tables();
    }

    /// The plot with all that a person chose, as a layout keeps it; empty for the one the table opens with.
    pub fn kept(&self) -> &str {
        self.beside.plan.kept()
    }

    /// Shows `table` in the place of the one before, by the same spec and over the same overlays; the points drawn stay
    /// until its own are read. A range goes where a column it is of has another unit, and a plot that had nothing to
    /// show opens as a new one does.
    ///
    /// Giving the same one again costs nothing, so a caller may do it each frame.
    pub fn set_table(&mut self, table: OpenTable) {
        let before = std::mem::replace(&mut self.table, table);
        if read::is_one(&before, &self.table) {
            return;
        }
        let columns = self.table.source.columns();
        let mut spec = self.spec.take().or_else(|| first_plot(columns).ok());
        if let Some(spec) = &mut spec {
            if !read::has_units_of(spec, before.source.columns(), columns) {
                edit::fit_all(spec);
            }
        }
        self.spec = spec;
        self.fit_tables();
    }

    /// Finds out anew what of the spec and the overlays can be drawn.
    fn fit_tables(&mut self) {
        let spec = self.spec.as_ref();
        self.fault = spec.and_then(|spec| {
            let is_full = spec.curves.len() > edit::CURVES_MAX;
            let full = is_full.then(|| format!("A plot has {} curves at most.", edit::CURVES_MAX));
            full.or_else(|| spec.check(self.table.source.columns()).err().map(|why| format!("{}.", words::said(&why))))
        });
        let fits = spec.filter(|_| self.fault.is_none() && self.overlays.is_empty());
        let laid = fits.and_then(|spec| self.beside.arrange(&self.table, spec));
        let (tables, mut left_out) = match laid {
            Some(tables) => (tables, Vec::new()),
            None => Tables::new(self.table.clone(), &self.own, &self.overlays, spec),
        };
        if let Some(spec) = spec {
            self.beside.plan.keep(spec, self.table.source.columns());
        }
        left_out.extend(self.beside.plan.left_out().iter().map(|why| sw_panels::shown(why)));
        self.left_out = left_out;
        if !tables.is_same(&self.tables) {
            self.tables = Arc::new(tables);
        }
    }

    /// Makes `changes`.
    fn change(&mut self, ui: &Ui, changes: Vec<Change>) {
        let Some(mut spec) = self.spec.clone().filter(|_| !changes.is_empty()) else {
            return;
        };
        for change in changes {
            match change {
                Change::Beside(edit) => self.beside.apply(edit, &mut spec),
                change => edit::apply(&mut spec, change),
            }
        }
        self.beside.plan.changed(&spec);
        self.spec = Some(spec);
        self.fit_tables();
        // spirit-level: allow(egui-repaint-every-frame) reached only when a menu or a hand changed the plot
        ui.ctx().request_repaint();
    }

    /// A frame of the plot under its own bar in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
        self.own_bar(ui);
        self.body(ui);
    }

    /// The plot without a bar, for one who has its [groups](Self::groups) in another.
    pub fn body(&mut self, ui: &mut Ui) {
        self.begin_drawing(ui);
        let mut changes = std::mem::take(&mut self.pending);
        let Some(mut spec) = self.spec.clone() else {
            ui.label(words::NOTHING);
            return;
        };
        if self.beside.poll(&mut spec) {
            self.spec = Some(spec.clone());
            self.fit_tables();
        }
        if let Some(fault) = self.fault.clone() {
            self.fault_ui(ui, &fault);
            return;
        }
        self.take_picks(ui);
        self.reads.take();
        if self.tables.is_growing() {
            ui.ctx().request_repaint_after(LOOK_AGAIN);
        }
        self.hold(ui);
        if self.tables.all().all(|table| table.source.row_count().get() == 0) {
            let is_growing = self.table.source.state() == TableState::Growing;
            let why = if is_growing { words::NO_ROWS_YET } else { words::NO_ROWS };
            self.without_chart(ui, &spec, why, &mut changes);
            self.drawn_line(ui);
        } else {
            let notes = self.plot(ui, (&spec, &self.beside.plan.laid_spec(&spec)), &mut changes);
            self.notes_ui(ui, notes);
        }
        let asked = changes.len();
        changes.retain(|change| *change != Change::Listing);
        self.beside.others.list(changes.len() != asked);
        changes.retain(|change| match change {
            Change::Tick(at) => {
                self.ticked = Some(*at);
                false
            }
            _ => true,
        });
        self.change(ui, changes);
    }

    /// Why the spec can't be shown, and the way back to one that can.
    fn fault_ui(&mut self, ui: &mut Ui, fault: &str) {
        ui.label(format!("This plot does not fit the table. {fault}"));
        let first = first_plot(self.table.source.columns()).ok();
        let button = ui.add_enabled(first.is_some(), egui::Button::new("Plot the first columns"));
        let off = first.is_none().then_some("the table has no measured column of numbers.");
        let button = Tip::new("Plot the first columns")
            .text("Shows the plot a new table opens with.")
            .off_because(off)
            .show(button);
        if let Some(first) = first.filter(|_| button.clicked()) {
            self.set_spec(first);
        }
    }

    /// Finds out whether a button is held that was pressed on the plot: what lies under the plot keeps its height until it is
    /// let go.
    fn hold(&mut self, ui: &Ui) {
        let from = ui.input(|i| i.pointer.press_origin());
        self.is_pressed = from.zip(self.lies).is_some_and(|(from, lies)| lies.contains(from));
    }

    /// Reads which rows of each table have a point in `area`: the points drawn are not all there are.
    fn pick_box(&mut self, ui: &Ui, scene: &Scene, area: Area, adds: bool) {
        let scene = scene.clone();
        let before: Vec<_> = scene.tables.all().map(|table| (table.at.clone(), Picked::of(ui.ctx(), &table.at))).collect();
        self.picks.ask(move || {
            let rows = scene.plot.rows_in(&scene.tables.views(), &scene.spec, area).map_err(|why| words::said(&why))?;
            let mut boxed: Vec<(DataRefOwned, Picked, RowSet)> = Vec::new();
            for ((at, before), rows) in before.into_iter().zip(rows) {
                // two curves of one table share its rows
                if let Some((.., all)) = boxed.iter_mut().find(|(its, ..)| *its == at) {
                    rows.ranges().iter().for_each(|stretch| all.insert(stretch.clone()));
                } else {
                    boxed.push((at, before, rows));
                }
            }
            Ok(boxed.into_iter().map(|(at, before, rows)| Boxed::new(at, Arc::new(rows), adds, before)).collect())
        });
    }

    /// Picks what a box held, once it is read. What a person picked meanwhile stays: then the rows are joined once more.
    fn take_picks(&mut self, ui: &Ui) {
        match self.picks.poll() {
            Some(Ok(boxed)) => {
                let now: Vec<_> = boxed.iter().map(|boxed| Picked::of(ui.ctx(), &boxed.at)).collect();
                if boxed.iter().zip(&now).all(|(boxed, now)| boxed.before.rows() == now.rows()) {
                    for (boxed, now) in boxed.into_iter().zip(now) {
                        let mut picked = boxed.after;
                        picked.columns = now.columns;
                        picked.give(ui.ctx(), &boxed.at);
                    }
                    return;
                }
                self.picks.ask(move || {
                    let again = boxed.into_iter().zip(now).map(|(boxed, now)| {
                        let adds = boxed.adds || boxed.before.rows() != now.rows();
                        Boxed::new(boxed.at, boxed.rows, adds, now)
                    });
                    Ok(again.collect())
                });
            }
            Some(Err(why)) => self.reads.failed = Some(why),
            None => {}
        }
    }
}
