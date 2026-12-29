//! A table's plot (DATA-5).
//!
//! What is read ([PlotData](eventfull_dataset_view::PlotData)) goes through a [Reading]; a frame only lays it out anew,
//! so a zoom moves what is there at once and the points between come when they are read.

mod added;
mod bars;
mod beside;
mod chart;
mod drawn;
mod edit;
mod fine;
mod hands;
mod menu;
mod notes;
mod pins;
mod pointed;
mod read;
mod shown;
#[cfg(not(target_arch = "wasm32"))]
mod still;
mod words;

pub use drawn::{Drawn, DrawnFields, DrawnOn, drawing_has_keys};
pub use pointed::{point_at_row, pointed_row};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use still::StillPlot;

use crate::open::OpenTable;
use crate::picked::Picked;
use crate::reading::{Reader, Reading};
use crate::rows;
use beside::Beside;
use chart::PlotChart;
use drawn::Drawing;
use edit::{AxisName, Change};
use egui::{Rect, TextWrapMode, Ui, UiBuilder, Vec2, vec2};
use eventfull_dataset::{RowSet, TableState};
use eventfull_dataset_view::{Area, PlotSpec};
use eventfull_store::Store;
use pins::Pins;
use read::{Reads, Scene, Tables};
use std::sync::{Arc, Weak};
use std::time::Duration;
use sw_api::sw_api_types::DataRefOwned;
use sw_plot_curves::first_plot;
use ve_chart::{AxisSide, View};
use ve_chart_ui::{ChartView, Drag};
use ve_theme::Tip;
use ww_si::Index;

/// How often a table that grows is looked at for new rows.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
/// The curves a legend names before the rest goes under a fold.
const LEGEND: usize = 8;
/// The room of the line before the name of a curve, in points: a little more than it takes.
const SWATCH: f32 = 20.0;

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

/// Draws the `named` curves of a legend: the first by `draw`, the rest under a fold.
fn folded(ui: &mut Ui, named: usize, mut draw: impl FnMut(&mut Ui, std::ops::Range<usize>)) {
    ui.horizontal_wrapped(|ui| draw(ui, 0..named.min(LEGEND)));
    if named > LEGEND {
        // spirit-level: allow(ui-more-count) the header of a fold that opens to every curve
        let header = format!("{} more curves", named - LEGEND);
        ve_basics::fold_rest(ui, "plot-legend", header, |ui| {
            ui.horizontal_wrapped(|ui| draw(ui, LEGEND..named));
        });
    }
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

/// What a legend is of.
struct Legend<'a> {
    tables: &'a Tables,
    spec: &'a PlotSpec,
    /// Whether the curves are those before what is chosen now, which is not read.
    is_older: bool,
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
    /// How many lines the notes took in the last frame.
    notes: usize,
    /// How high what stands over the plot was in the last frame, in points.
    over: f32,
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
            notes: 0,
            over: 0.0,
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
    pub(crate) fn set_project(&mut self, project: Option<Weak<Store>>) {
        self.beside.set_project(project);
    }

    /// The data of the project changed: the other tables are opened again.
    pub(crate) fn look_again(&mut self) {
        self.beside.others.look_again();
    }

    /// Shows the plot of the document `json`, that of [Self::kept]; one that can't be read is kept and named under the plot.
    pub(crate) fn set_kept(&mut self, json: &str) {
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
    pub(crate) fn kept(&self) -> &str {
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

    /// A frame of the plot in the room `ui` has; never waits.
    pub fn ui(&mut self, ui: &mut Ui) {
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
        let mut changes = Vec::new();
        self.over_ui(ui, &spec, &mut changes);
        if self.tables.all().all(|table| table.source.row_count().get() == 0) {
            let is_growing = self.table.source.state() == TableState::Growing;
            ui.label(if is_growing { words::NO_ROWS_YET } else { words::NO_ROWS });
        } else {
            let notes = self.plot(ui, (&spec, &self.beside.plan.laid_spec(&spec)), &mut changes);
            self.notes_ui(ui, notes);
        }
        let asked = changes.len();
        changes.retain(|change| *change != Change::Listing);
        self.beside.others.list(changes.len() != asked);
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

    /// What stands over the plot. What a person draws with comes first and the names of the curves last: a curve that is
    /// added moves none of the buttons and fields over it. While the plot is pressed all of it keeps its height, so the
    /// plot stays under the pointer; what has no room shows once the button is let go.
    fn over_ui(&mut self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) {
        let held = self.is_held(ui).then_some(self.over);
        let room = ui.available_rect_before_wrap();
        let mut child = ui.new_child(UiBuilder::new().id_salt("plot-over").max_rect(room));
        if let Some(height) = held {
            child.shrink_clip_rect(Rect::from_min_size(room.min, vec2(room.width(), height)));
        }
        self.draw_bar(&mut child);
        self.head(&mut child, spec, changes);
        self.names(&mut child, spec, changes);
        let used = child.min_size();
        self.over = held.unwrap_or(used.y);
        ui.allocate_space(vec2(used.x, self.over));
    }

    /// Whether a button that was pressed on the plot is down, or let go in this frame: a drag still ends in it.
    fn is_held(&mut self, ui: &Ui) -> bool {
        let from = ui.input(|i| i.pointer.press_origin());
        let is_pressed = from.zip(self.lies).is_some_and(|(from, lies)| lies.contains(from));
        let was_pressed = std::mem::replace(&mut self.is_pressed, is_pressed);
        if was_pressed && !is_pressed {
            // the next frame gives what stands over the plot its room
            ui.ctx().request_repaint();
        }
        was_pressed || is_pressed
    }

    /// The buttons of the axes, the fit, and those of the curves of other tables.
    fn head(&self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) {
        let columns = self.table.source.columns();
        ui.horizontal_wrapped(|ui| {
            for axis in AxisName::ALL {
                menu::axis(ui, spec, columns, axis, changes, &|ui, more, changes| self.more(ui, spec, more, changes));
            }
            let is_zoomed = AxisName::ALL.into_iter().any(|axis| axis.look(spec).range.is_some());
            let button = ui.add_enabled(is_zoomed, egui::Button::new("Fit all"));
            let off = (!is_zoomed).then_some("every axis fits already. Zoom or pan first.");
            let tip = Tip::new("Fit all").text("Shows every value again. A double-click in the plot does the same.");
            if tip.off_because(off).show(button).clicked() {
                changes.push(Change::FitAll);
            }
            fine::button(ui);
            self.beside_buttons(ui, spec, changes);
        });
    }

    /// The names of the curves, where there is more than one.
    fn names(&self, ui: &mut Ui, spec: &PlotSpec, changes: &mut Vec<Change>) {
        if !self.beside.plan.curves().is_empty() {
            let named = spec.curves.len() + self.beside.plan.curves().added().len();
            folded(ui, named, |ui, shown| self.beside_legend(ui, spec, shown, changes));
            return;
        }
        // the legend names the curves that are drawn, also while those chosen are not read
        let shown = self.reads.shown(&self.tables, spec);
        let (tables, drawn) = shown.as_ref().map_or((&self.tables, spec), |(tables, drawn)| (tables, drawn));
        let legend = Legend {
            tables,
            spec: drawn,
            is_older: !read::has_same_columns(drawn, spec),
        };
        let named = legend.tables.all().count() * legend.spec.curves.len();
        if named < 2 {
            return;
        }
        folded(ui, named, |ui, shown| self.legend(ui, &legend, shown, changes));
    }

    /// The curves `shown` of the legend, the own table's first; a click opens the menu of the curve.
    fn legend(&self, ui: &mut Ui, legend: &Legend<'_>, shown: std::ops::Range<usize>, changes: &mut Vec<Change>) {
        let Legend { tables, spec, is_older } = *legend;
        let columns = self.table.source.columns();
        for index in shown {
            // a spec that fits has a curve
            let (table, at) = (index / spec.curves.len().max(1), index % spec.curves.len().max(1));
            // of a plot of several tables that was shown before
            if !tables.draws(table, at) {
                continue;
            }
            let name = tables.curve_name(spec, table, at);
            let spacing = ui.spacing();
            let around = SWATCH + spacing.item_spacing.x + 2.0 * spacing.button_padding.x;
            let width = around + rows::button_text(ui, &name);
            rows::make_room(ui, width);
            ui.push_id(("plot-curve", index), |ui| {
                ui.horizontal(|ui| {
                    // a name longer than the tile is cut there, and its tip has all of it
                    ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                    ve_chart_ui::swatch(ui, &chart::look(Index::new(tables.look_of(spec.curves.len(), table, at))));
                    let button = ui.add_enabled_ui(!is_older, |ui| {
                        ui.menu_button(name.as_str(), |ui| {
                            menu::curve(ui, spec, columns, at, changes, &|ui, more, changes| self.more(ui, spec, more, changes));
                        })
                        .response
                    });
                    let off = is_older.then_some("the plot still shows the curves before the last choice, which is not read.");
                    let does = "Opens how the curve is drawn, its axis, and Remove. It holds for every table drawn.";
                    Tip::new(name.as_str()).text(does).off_because(off).show(button.inner);
                });
            });
        }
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
